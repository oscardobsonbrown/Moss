import AVFoundation
import CoreAudio
import CoreMedia
import Foundation
import Speech

#if canImport(FoundationModels)
import FoundationModels
#endif

// MARK: - JSON Stdout Emitter

private let stdoutLock = NSLock()

private func emitJSON(_ dict: [String: Any]) {
    stdoutLock.lock()
    defer { stdoutLock.unlock() }
    guard let data = try? JSONSerialization.data(withJSONObject: dict, options: []),
          let line = String(data: data, encoding: .utf8) else { return }
    FileHandle.standardOutput.write(Data((line + "\n").utf8))
}

// MARK: - Progressive 16 kHz Mono Int16 WAV Writer (called only on non-RT serial queue)

final class WavWriter {
    private let url: URL
    private let handle: FileHandle?
    private var dataBytes: UInt32 = 0
    private let sampleRate: UInt32 = 16_000
    private var scratch: [Int16] = []

    init(path: String) {
        self.url = URL(fileURLWithPath: path)
        FileManager.default.createFile(atPath: path, contents: nil)
        let h = try? FileHandle(forWritingTo: url)
        self.handle = h
        if h == nil {
            emitJSON(["type": "error", "message": "Could not open audio file for writing."])
        } else {
            writeHeader(dataBytes: 0)
        }
    }

    private func writeHeader(dataBytes: UInt32) {
        guard let h = handle else { return }
        var hdr = Data(capacity: 44)
        func appendLE<T: FixedWidthInteger>(_ val: T) {
            var le = val.littleEndian
            withUnsafeBytes(of: &le) { hdr.append(contentsOf: $0) }
        }
        hdr.append(contentsOf: "RIFF".utf8)
        appendLE(UInt32(36) &+ dataBytes)
        hdr.append(contentsOf: "WAVE".utf8)
        hdr.append(contentsOf: "fmt ".utf8)
        appendLE(UInt32(16))
        appendLE(UInt16(1)) // PCM
        appendLE(UInt16(1)) // Mono
        appendLE(sampleRate)
        appendLE(sampleRate * 2)
        appendLE(UInt16(2))
        appendLE(UInt16(16))
        hdr.append(contentsOf: "data".utf8)
        appendLE(dataBytes)
        try? h.seek(toOffset: 0)
        try? h.write(contentsOf: hdr)
    }

    func append(floatSamples: [Float]) {
        guard let h = handle, !floatSamples.isEmpty else { return }
        let n = floatSamples.count
        if scratch.count < n {
            scratch = [Int16](repeating: 0, count: n)
        }
        for i in 0..<n {
            let clamped = max(-1.0, min(1.0, floatSamples[i]))
            scratch[i] = Int16(clamped * 32767.0).littleEndian
        }
        let byteCount = n * MemoryLayout<Int16>.size
        // Guard against 32-bit RIFF WAV overflow (> ~37 hours @ 16 kHz mono).
        if UInt64(dataBytes) + UInt64(byteCount) > UInt64(UInt32.max - 64) {
            return
        }
        scratch.withUnsafeBufferPointer { buf in
            guard let base = buf.baseAddress else { return }
            let data = Data(bytesNoCopy: UnsafeMutableRawPointer(mutating: base), count: byteCount, deallocator: .none)
            try? h.write(contentsOf: data)
        }
        dataBytes &+= UInt32(byteCount)
    }

    func finish() {
        writeHeader(dataBytes: dataBytes)
        try? handle?.synchronize()
        try? handle?.close()
    }
}

// MARK: - Stateful Anti-Aliased 16 kHz Mono Resampler (non-RT serial queue only)

final class Resampler16k {
    private let sourceFormat: AVAudioFormat
    private let targetFormat: AVAudioFormat
    private let converter: AVAudioConverter?

    init(sourceRate: Double) {
        let rate = max(8_000.0, sourceRate)
        self.sourceFormat = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1, interleaved: false)!
        self.targetFormat = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000.0, channels: 1, interleaved: false)!
        if abs(rate - 16_000.0) > 1.0 {
            self.converter = AVAudioConverter(from: sourceFormat, to: targetFormat)
        } else {
            self.converter = nil
        }
    }

    func process(_ mono: [Float]) -> [Float] {
        guard !mono.isEmpty else { return [] }
        guard let conv = converter else { return mono }
        guard let inBuf = AVAudioPCMBuffer(pcmFormat: sourceFormat, frameCapacity: AVAudioFrameCount(mono.count)) else {
            return []
        }
        inBuf.frameLength = AVAudioFrameCount(mono.count)
        if let dst = inBuf.floatChannelData?[0] {
            mono.withUnsafeBufferPointer { ptr in
                if let base = ptr.baseAddress {
                    dst.update(from: base, count: mono.count)
                }
            }
        }
        let ratio = 16_000.0 / sourceFormat.sampleRate
        let outCap = AVAudioFrameCount(ceil(Double(mono.count) * ratio) + 64)
        guard let outBuf = AVAudioPCMBuffer(pcmFormat: targetFormat, frameCapacity: outCap) else {
            return []
        }
        var err: NSError?
        var consumed = false
        conv.convert(to: outBuf, error: &err) { _, status in
            if consumed {
                status.pointee = .noDataNow
                return nil
            }
            consumed = true
            status.pointee = .haveData
            return inBuf
        }
        let outFrames = Int(outBuf.frameLength)
        guard outFrames > 0, let outCh = outBuf.floatChannelData?[0] else { return [] }
        return Array(UnsafeBufferPointer(start: outCh, count: outFrames))
    }
}

// MARK: - Live Channel Transcriber Protocol

protocol LiveTranscriber: AnyObject {
    func start()
    func append(samples16k: [Float])
    func stop()
}

// MARK: - Modern On-Device SpeechAnalyzer + SpeechTranscriber (macOS 26+ SDK)

#if compiler(>=6.2)
@available(macOS 26.0, *)
final class ModernChannelTranscriber: LiveTranscriber {
    let channel: Int
    private let queue: DispatchQueue
    private var continuation: AsyncStream<AnalyzerInput>.Continuation?
    private var targetFormat: AVAudioFormat?
    private let sourceFormat16kFloat: AVAudioFormat
    private var converter: AVAudioConverter?
    private var runTask: Task<Void, Never>?
    private var resultsTask: Task<Void, Error>?
    private var ready = false
    private var stopped = false
    private var pendingChunks: [[Float]] = []
    private let finishSem = DispatchSemaphore(value: 0)
    private var startedTask = false

    init(channel: Int) {
        self.channel = channel
        self.queue = DispatchQueue(label: "app.moss.speech.ch\(channel)")
        self.sourceFormat16kFloat = AVAudioFormat(
            commonFormat: .pcmFormatFloat32,
            sampleRate: 16_000,
            channels: 1,
            interleaved: false
        )!
    }

    func start() {
        var shouldStart = false
        queue.sync {
            if !startedTask {
                startedTask = true
                stopped = false
                shouldStart = true
            }
        }
        guard shouldStart else { return }

        let ch = self.channel
        runTask = Task.detached(priority: .userInitiated) { [weak self] in
            guard let self = self else { return }
            defer { self.finishSem.signal() }
            do {
                let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale.current)
                    ?? Locale(identifier: "en_US")
                let transcriber = SpeechTranscriber(
                    locale: locale,
                    transcriptionOptions: [],
                    reportingOptions: [.volatileResults],
                    attributeOptions: [.audioTimeRange]
                )
                let analyzer = SpeechAnalyzer(modules: [transcriber])
                let bestFmt = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber])
                    ?? AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)!

                let (stream, cont) = AsyncStream<AnalyzerInput>.makeStream()
                let needsConv = !(bestFmt.sampleRate == 16_000 && bestFmt.channelCount == 1
                    && (bestFmt.commonFormat == .pcmFormatInt16 || bestFmt.commonFormat == .pcmFormatFloat32)
                    && !bestFmt.isInterleaved)
                    && !(bestFmt.sampleRate == 16_000 && bestFmt.channelCount == 1 && bestFmt.commonFormat == .pcmFormatInt16)
                let conv: AVAudioConverter? = needsConv
                    ? AVAudioConverter(from: self.sourceFormat16kFloat, to: bestFmt)
                    : nil

                let resTask = Task<Void, Error> {
                    for try await res in transcriber.results {
                        if Task.isCancelled { break }
                        let text = String(res.text.characters)
                            .trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !text.isEmpty else { continue }
                        let startSec = res.range.start.seconds
                        let durSec = res.range.duration.seconds
                        let startMs = startSec.isFinite && startSec >= 0 ? UInt64(startSec * 1000.0) : 0
                        let endSec = startSec + max(0.0, durSec)
                        let endMs = endSec.isFinite && endSec >= 0 ? max(startMs + 250, UInt64(endSec * 1000.0)) : startMs + 500
                        if res.isFinal {
                            emitJSON([
                                "type": "segment",
                                "channel": ch,
                                "start_ms": startMs,
                                "end_ms": endMs,
                                "text": text,
                            ])
                        } else {
                            emitJSON([
                                "type": "partial",
                                "channel": ch,
                                "start_ms": startMs,
                                "text": text,
                            ])
                        }
                    }
                }
                self.queue.sync { self.resultsTask = resTask }

                try await analyzer.start(inputSequence: stream)

                // Drain backlog strictly inside the serial queue BEFORE marking ready so order
                // is preserved and AVAudioConverter is never accessed concurrently.
                self.queue.sync {
                    self.continuation = cont
                    self.targetFormat = bestFmt
                    self.converter = conv
                    for chunk in self.pendingChunks {
                        self.yieldChunkOnQueue(chunk, cont: cont, targetFmt: bestFmt, conv: conv)
                    }
                    self.pendingChunks.removeAll()
                    self.ready = true
                    if self.stopped {
                        cont.finish()
                        self.continuation = nil
                    }
                }

                try await analyzer.finalizeAndFinishThroughEndOfInput()
                try await resTask.value
            } catch {
                self.queue.sync { self.resultsTask?.cancel() }
                if !Task.isCancelled {
                    emitJSON([
                        "type": "status",
                        "message": "Live speech recognition warning (ch \(ch)): \(error.localizedDescription)",
                    ])
                }
            }
        }
    }

    private func yieldChunkOnQueue(
        _ samples16k: [Float],
        cont: AsyncStream<AnalyzerInput>.Continuation,
        targetFmt: AVAudioFormat,
        conv: AVAudioConverter?
    ) {
        guard !samples16k.isEmpty else { return }
        if targetFmt.commonFormat == .pcmFormatInt16 && targetFmt.sampleRate == 16_000 && targetFmt.channelCount == 1 {
            guard let buf = AVAudioPCMBuffer(pcmFormat: targetFmt, frameCapacity: AVAudioFrameCount(samples16k.count)) else { return }
            buf.frameLength = AVAudioFrameCount(samples16k.count)
            if let dst = buf.int16ChannelData?[0] {
                for i in 0..<samples16k.count {
                    let c = max(-1.0, min(1.0, samples16k[i]))
                    dst[i] = Int16(c * 32767.0)
                }
            }
            cont.yield(AnalyzerInput(buffer: buf))
            return
        }

        if targetFmt.commonFormat == .pcmFormatFloat32 && targetFmt.sampleRate == 16_000 && targetFmt.channelCount == 1 && !targetFmt.isInterleaved {
            guard let buf = AVAudioPCMBuffer(pcmFormat: targetFmt, frameCapacity: AVAudioFrameCount(samples16k.count)) else { return }
            buf.frameLength = AVAudioFrameCount(samples16k.count)
            if let dst = buf.floatChannelData?[0] {
                samples16k.withUnsafeBufferPointer { ptr in
                    if let base = ptr.baseAddress {
                        dst.update(from: base, count: samples16k.count)
                    }
                }
            }
            cont.yield(AnalyzerInput(buffer: buf))
            return
        }

        guard let converter = conv,
              let inBuf = AVAudioPCMBuffer(pcmFormat: sourceFormat16kFloat, frameCapacity: AVAudioFrameCount(samples16k.count)) else {
            return
        }
        inBuf.frameLength = AVAudioFrameCount(samples16k.count)
        if let dst = inBuf.floatChannelData?[0] {
            samples16k.withUnsafeBufferPointer { ptr in
                if let base = ptr.baseAddress {
                    dst.update(from: base, count: samples16k.count)
                }
            }
        }
        let ratio = targetFmt.sampleRate / 16_000.0
        let outCap = AVAudioFrameCount(ceil(Double(samples16k.count) * ratio) + 64)
        guard let outBuf = AVAudioPCMBuffer(pcmFormat: targetFmt, frameCapacity: outCap) else { return }
        var err: NSError?
        var consumed = false
        converter.convert(to: outBuf, error: &err) { _, status in
            if consumed {
                status.pointee = .noDataNow
                return nil
            }
            consumed = true
            status.pointee = .haveData
            return inBuf
        }
        if outBuf.frameLength > 0 {
            cont.yield(AnalyzerInput(buffer: outBuf))
        }
    }

    func append(samples16k: [Float]) {
        guard !samples16k.isEmpty else { return }
        queue.async { [weak self] in
            guard let self = self, !self.stopped else { return }
            if !self.ready {
                if self.pendingChunks.count < 64 {
                    self.pendingChunks.append(samples16k)
                }
                return
            }
            if let cont = self.continuation, let fmt = self.targetFormat {
                self.yieldChunkOnQueue(samples16k, cont: cont, targetFmt: fmt, conv: self.converter)
            }
        }
    }

    func stop() {
        var didStart = false
        queue.sync {
            stopped = true
            didStart = startedTask
            continuation?.finish()
            continuation = nil
        }
        if didStart {
            let timedOut = finishSem.wait(timeout: .now() + 2.5) == .timedOut
            if timedOut {
                queue.sync {
                    resultsTask?.cancel()
                    runTask?.cancel()
                }
            }
        }
    }
}
#endif

// MARK: - Legacy On-Device Channel Speech Recognizer (macOS 14–15 fallback)

final class LegacyChannelTranscriber: LiveTranscriber {
    let channel: Int
    private let recognizer: SFSpeechRecognizer?
    private let lock = NSLock()
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var lastCommittedText: String = ""
    private var lastSegmentStartMs: UInt64 = 0
    private var currentTaskStartedAt: Date = Date()
    private var taskGeneration: UInt64 = 0
    private var elapsedProvider: () -> UInt64
    private var stopped = false
    private let targetFormat: AVAudioFormat

    init(channel: Int, elapsedProvider: @escaping () -> UInt64) {
        self.channel = channel
        self.elapsedProvider = elapsedProvider
        self.recognizer = SFSpeechRecognizer(locale: Locale.current) ?? SFSpeechRecognizer(locale: Locale(identifier: "en-US"))
        self.targetFormat = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false)!
    }

    func start() {
        let status = SFSpeechRecognizer.authorizationStatus()
        if status == .authorized {
            startIfAvailable()
        } else if status == .notDetermined {
            SFSpeechRecognizer.requestAuthorization { [weak self] newStatus in
                if newStatus == .authorized {
                    self?.startIfAvailable()
                } else {
                    emitJSON(["type": "status", "message": "Speech recognition permission not granted."])
                }
            }
        } else {
            emitJSON(["type": "status", "message": "Speech recognition permission denied in System Settings."])
        }
    }

    private func startIfAvailable() {
        guard let rec = recognizer, rec.isAvailable else { return }
        lock.lock()
        defer { lock.unlock() }
        if stopped { return }
        startTaskLocked(rec: rec)
    }

    private func startTaskLocked(rec: SFSpeechRecognizer) {
        self.taskGeneration &+= 1
        let gen = self.taskGeneration
        task?.cancel()
        request?.endAudio()
        let req = SFSpeechAudioBufferRecognitionRequest()
        req.shouldReportPartialResults = true
        if rec.supportsOnDeviceRecognition {
            req.requiresOnDeviceRecognition = true
        }
        if #available(macOS 13.0, *) {
            req.addsPunctuation = true
        }
        self.request = req
        self.lastSegmentStartMs = elapsedProvider()
        self.lastCommittedText = ""
        self.currentTaskStartedAt = Date()

        self.task = rec.recognitionTask(with: req) { [weak self] result, error in
            guard let self = self else { return }
            self.lock.lock()
            let current = !self.stopped && self.taskGeneration == gen
            self.lock.unlock()
            guard current else { return }

            if let res = result {
                let text = res.bestTranscription.formattedString.trimmingCharacters(in: .whitespacesAndNewlines)
                let nowMs = self.elapsedProvider()
                if !text.isEmpty {
                    if res.isFinal {
                        self.flushText(text, endMs: nowMs)
                    } else {
                        self.handlePartial(text, nowMs: nowMs)
                    }
                }
            }
            if error != nil {
                DispatchQueue.global().asyncAfter(deadline: .now() + 0.25) { [weak self] in
                    self?.rolloverIfGeneration(gen)
                }
            }
        }
    }

    private func handlePartial(_ fullText: String, nowMs: UInt64) {
        lock.lock()
        let delta: String
        if !lastCommittedText.isEmpty && fullText.hasPrefix(lastCommittedText) {
            delta = String(fullText.dropFirst(lastCommittedText.count)).trimmingCharacters(in: .whitespacesAndNewlines)
        } else {
            delta = fullText
        }
        let startMs = lastSegmentStartMs
        lock.unlock()

        if !delta.isEmpty {
            emitJSON([
                "type": "partial",
                "channel": channel,
                "start_ms": startMs,
                "text": delta,
            ])
            if delta.count >= 48 && (delta.hasSuffix(".") || delta.hasSuffix("?") || delta.hasSuffix("!")) {
                lock.lock()
                lastCommittedText = fullText
                lastSegmentStartMs = nowMs
                lock.unlock()
                emitJSON([
                    "type": "segment",
                    "channel": channel,
                    "start_ms": startMs,
                    "end_ms": max(nowMs, startMs + 500),
                    "text": delta,
                ])
            }
        }
    }

    private func flushText(_ fullText: String, endMs: UInt64) {
        lock.lock()
        let delta: String
        if !lastCommittedText.isEmpty && fullText.hasPrefix(lastCommittedText) {
            delta = String(fullText.dropFirst(lastCommittedText.count)).trimmingCharacters(in: .whitespacesAndNewlines)
        } else {
            delta = fullText
        }
        let startMs = lastSegmentStartMs
        lastCommittedText = fullText
        lastSegmentStartMs = endMs
        lock.unlock()

        if !delta.isEmpty {
            emitJSON([
                "type": "segment",
                "channel": channel,
                "start_ms": startMs,
                "end_ms": max(endMs, startMs + 500),
                "text": delta,
            ])
        }
    }

    func append(samples16k: [Float]) {
        guard !samples16k.isEmpty else { return }
        lock.lock()
        let needsRollover = !stopped && request != nil && Date().timeIntervalSince(currentTaskStartedAt) > 48.0
        lock.unlock()

        if needsRollover {
            rollover()
        }

        // Re-fetch request AFTER rollover so we never append to an ended request.
        lock.lock()
        let activeReq = stopped ? nil : request
        lock.unlock()

        guard let req = activeReq else { return }
        guard let buf = AVAudioPCMBuffer(pcmFormat: targetFormat, frameCapacity: AVAudioFrameCount(samples16k.count)) else { return }
        buf.frameLength = AVAudioFrameCount(samples16k.count)
        if let ch = buf.floatChannelData?[0] {
            samples16k.withUnsafeBufferPointer { ptr in
                if let base = ptr.baseAddress {
                    ch.update(from: base, count: samples16k.count)
                }
            }
        }
        req.append(buf)
    }

    private func rolloverIfGeneration(_ expected: UInt64) {
        guard let rec = recognizer, rec.isAvailable else { return }
        lock.lock()
        defer { lock.unlock() }
        if stopped || taskGeneration != expected { return }
        request?.endAudio()
        startTaskLocked(rec: rec)
    }

    func rollover() {
        guard let rec = recognizer, rec.isAvailable else { return }
        lock.lock()
        defer { lock.unlock() }
        if stopped { return }
        request?.endAudio()
        startTaskLocked(rec: rec)
    }

    func stop() {
        lock.lock()
        stopped = true
        taskGeneration &+= 1
        let req = request
        let t = task
        request = nil
        task = nil
        lock.unlock()
        req?.endAudio()
        Thread.sleep(forTimeInterval: 0.35)
        t?.finish()
    }
}

private func makeLiveTranscriber(channel: Int, elapsedProvider: @escaping () -> UInt64) -> LiveTranscriber {
    #if compiler(>=6.2)
    if #available(macOS 26.0, *) {
        return ModernChannelTranscriber(channel: channel)
    }
    #endif
    return LegacyChannelTranscriber(channel: channel, elapsedProvider: elapsedProvider)
}

// MARK: - Core Audio System Process Tap (macOS 14.2+)

@available(macOS 14.2, *)
final class SystemAudioTap {
    private var tapID: AudioObjectID = AudioObjectID(kAudioObjectUnknown)
    private var aggregateID: AudioObjectID = AudioObjectID(kAudioObjectUnknown)
    private var ioProcID: AudioDeviceIOProcID?
    private var sampleRate: Double = 48_000.0
    private let ioQueue = DispatchQueue(label: "app.moss.systap.io")
    private var onMonoFrames: ([Float], Double) -> Void

    init(onMonoFrames: @escaping ([Float], Double) -> Void) {
        self.onMonoFrames = onMonoFrames
    }

    deinit {
        stop()
    }

    func start() -> Bool {
        let tapDesc = CATapDescription(stereoGlobalTapButExcludeProcesses: [])
        tapDesc.uuid = UUID()
        tapDesc.muteBehavior = .unmuted
        tapDesc.isPrivate = true
        tapDesc.isExclusive = true

        var createdTap = AudioObjectID(kAudioObjectUnknown)
        let tapStatus = AudioHardwareCreateProcessTap(tapDesc, &createdTap)
        guard tapStatus == noErr, createdTap != AudioObjectID(kAudioObjectUnknown) else {
            return false
        }
        self.tapID = createdTap

        let aggUID = "app.moss.systap.\(UUID().uuidString)"
        let tapEntry: [String: Any] = [
            kAudioSubTapUIDKey as String: tapDesc.uuid.uuidString,
            kAudioSubTapDriftCompensationKey as String: true,
        ]
        let aggDesc: [String: Any] = [
            kAudioAggregateDeviceNameKey as String: "Moss System Tap",
            kAudioAggregateDeviceUIDKey as String: aggUID,
            kAudioAggregateDeviceIsPrivateKey as String: true,
            kAudioAggregateDeviceIsStackedKey as String: false,
            kAudioAggregateDeviceTapAutoStartKey as String: true,
            kAudioAggregateDeviceTapListKey as String: [tapEntry],
        ]

        var createdAgg = AudioObjectID(kAudioObjectUnknown)
        let aggStatus = AudioHardwareCreateAggregateDevice(aggDesc as CFDictionary, &createdAgg)
        guard aggStatus == noErr, createdAgg != AudioObjectID(kAudioObjectUnknown) else {
            AudioHardwareDestroyProcessTap(createdTap)
            self.tapID = AudioObjectID(kAudioObjectUnknown)
            return false
        }
        self.aggregateID = createdAgg

        var sr: Float64 = 48_000.0
        var srSize = UInt32(MemoryLayout<Float64>.size)
        var srAddr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyNominalSampleRate,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        if AudioObjectGetPropertyData(createdAgg, &srAddr, 0, nil, &srSize, &sr) == noErr, sr > 0 {
            self.sampleRate = sr
        }

        var procID: AudioDeviceIOProcID?
        let srCopy = self.sampleRate
        let status = AudioDeviceCreateIOProcIDWithBlock(&procID, createdAgg, ioQueue) { [weak self] _, inInputData, _, _, _ in
            guard let self = self else { return }
            let bufList = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: inInputData))
            guard !bufList.isEmpty else { return }

            if bufList.count > 1 {
                // Non-interleaved buffers: one AudioBuffer per channel.
                guard let first = bufList.first, first.mData != nil else { return }
                let frames = Int(first.mDataByteSize) / MemoryLayout<Float>.size
                guard frames > 0 else { return }
                var mono = [Float](repeating: 0, count: frames)
                var activeChannels = 0
                for buf in bufList {
                    guard let data = buf.mData else { continue }
                    let n = min(frames, Int(buf.mDataByteSize) / MemoryLayout<Float>.size)
                    let ptr = data.bindMemory(to: Float.self, capacity: n)
                    for f in 0..<n { mono[f] += ptr[f] }
                    activeChannels += 1
                }
                if activeChannels > 1 {
                    let inv = 1.0 / Float(activeChannels)
                    for f in 0..<frames { mono[f] *= inv }
                }
                self.onMonoFrames(mono, srCopy)
            } else if let firstBuf = bufList.first, let mData = firstBuf.mData {
                // Interleaved buffer.
                let channels = max(1, Int(firstBuf.mNumberChannels))
                let totalFloats = Int(firstBuf.mDataByteSize) / MemoryLayout<Float>.size
                let frames = totalFloats / channels
                guard frames > 0 else { return }
                let ptr = mData.bindMemory(to: Float.self, capacity: totalFloats)
                var mono = [Float](repeating: 0, count: frames)
                if channels == 1 {
                    for f in 0..<frames { mono[f] = ptr[f] }
                } else {
                    let inv = 1.0 / Float(channels)
                    for f in 0..<frames {
                        var sum: Float = 0
                        for c in 0..<channels { sum += ptr[f * channels + c] }
                        mono[f] = sum * inv
                    }
                }
                self.onMonoFrames(mono, srCopy)
            }
        }
        guard status == noErr, let validProc = procID else {
            stop()
            return false
        }
        self.ioProcID = validProc
        if AudioDeviceStart(createdAgg, validProc) != noErr {
            stop()
            return false
        }
        return true
    }

    func stop() {
        if let proc = ioProcID, aggregateID != AudioObjectID(kAudioObjectUnknown) {
            AudioDeviceStop(aggregateID, proc)
            AudioDeviceDestroyIOProcID(aggregateID, proc)
            ioProcID = nil
        }
        ioQueue.sync {}
        if aggregateID != AudioObjectID(kAudioObjectUnknown) {
            AudioHardwareDestroyAggregateDevice(aggregateID)
            aggregateID = AudioObjectID(kAudioObjectUnknown)
        }
        if tapID != AudioObjectID(kAudioObjectUnknown) {
            AudioHardwareDestroyProcessTap(tapID)
            tapID = AudioObjectID(kAudioObjectUnknown)
        }
    }
}

private func rmsLevel(_ samples: [Float]) -> Float {
    guard !samples.isEmpty else { return 0 }
    var sum: Float = 0
    for s in samples { sum += s * s }
    let rms = sqrt(sum / Float(samples.count))
    return min(1.0, rms * 5.0)
}

// MARK: - Recorder Session Runner

final class RecorderRunner {
    private let source: String
    private let micWriter: WavWriter
    private let sysWriter: WavWriter?
    private let engine = AVAudioEngine()
    private var sysTap: AnyObject?
    private var micTranscriber: LiveTranscriber?
    private var sysTranscriber: LiveTranscriber?
    private let micQueue = DispatchQueue(label: "app.moss.mic.proc")
    private let sysQueue = DispatchQueue(label: "app.moss.sys.proc")
    private var micResampler: Resampler16k?
    private var sysResampler: Resampler16k?

    private let stateLock = NSLock()
    private var paused = false
    private var stopped = false
    private var accumulatedMs: UInt64 = 0
    private var segmentStart: Date = Date()
    private var lastMicLevel: Float = 0
    private var lastSysLevel: Float = 0

    init(source: String, micPath: String, sysPath: String) {
        self.source = source
        self.micWriter = WavWriter(path: micPath)
        self.sysWriter = (source == "both") ? WavWriter(path: sysPath) : nil
    }

    func currentElapsedMs() -> UInt64 {
        stateLock.lock()
        defer { stateLock.unlock() }
        if paused { return accumulatedMs }
        let delta = UInt64(max(0, Date().timeIntervalSince(segmentStart) * 1000.0))
        return accumulatedMs + delta
    }

    func run() {
        let inputNode = engine.inputNode
        let inputFormat = inputNode.outputFormat(forBus: 0)
        guard inputFormat.sampleRate > 0 && inputFormat.channelCount > 0 else {
            emitJSON(["type": "error", "message": "No microphone input device available."])
            micWriter.finish()
            sysWriter?.finish()
            emitJSON(["type": "stopped", "duration_ms": 0])
            return
        }

        let micTx = makeLiveTranscriber(channel: 0) { [weak self] in self?.currentElapsedMs() ?? 0 }
        self.micTranscriber = micTx
        micTx.start()

        self.micResampler = Resampler16k(sourceRate: inputFormat.sampleRate)
        let channels = Int(inputFormat.channelCount)
        inputNode.installTap(onBus: 0, bufferSize: 2048, format: inputFormat) { [weak self] buffer, _ in
            guard let self = self else { return }
            let frames = Int(buffer.frameLength)
            guard frames > 0, let chData = buffer.floatChannelData else { return }
            var mono = [Float](repeating: 0, count: frames)
            if channels == 1 {
                mono.withUnsafeMutableBufferPointer { dst in
                    dst.baseAddress?.update(from: chData[0], count: frames)
                }
            } else {
                let inv = 1.0 / Float(channels)
                for f in 0..<frames {
                    var sum: Float = 0
                    for c in 0..<channels { sum += chData[c][f] }
                    mono[f] = sum * inv
                }
            }
            // Offload resampling, WAV disk write, and STT feeding off the real-time audio thread.
            self.micQueue.async { [weak self] in
                guard let self = self else { return }
                self.stateLock.lock()
                let skip = self.paused || self.stopped
                self.stateLock.unlock()
                if skip { return }

                let pcm16k = self.micResampler?.process(mono) ?? mono
                let lvl = rmsLevel(pcm16k)
                self.stateLock.lock()
                self.lastMicLevel = lvl
                self.stateLock.unlock()

                self.micWriter.append(floatSamples: pcm16k)
                self.micTranscriber?.append(samples16k: pcm16k)
            }
        }

        do {
            try engine.start()
        } catch {
            emitJSON(["type": "error", "message": "Could not start microphone: \(error.localizedDescription)"])
            engine.inputNode.removeTap(onBus: 0)
            micTx.stop()
            micWriter.finish()
            sysWriter?.finish()
            emitJSON(["type": "stopped", "duration_ms": 0])
            return
        }

        stateLock.lock()
        segmentStart = Date()
        accumulatedMs = 0
        stateLock.unlock()

        if source == "both" {
            if #available(macOS 14.2, *) {
                let sysTx = makeLiveTranscriber(channel: 1) { [weak self] in self?.currentElapsedMs() ?? 0 }
                self.sysTranscriber = sysTx
                sysTx.start()
                let tap = SystemAudioTap { [weak self] mono, sr in
                    guard let self = self else { return }
                    self.sysQueue.async { [weak self] in
                        guard let self = self else { return }
                        self.stateLock.lock()
                        let skip = self.paused || self.stopped
                        self.stateLock.unlock()
                        if skip { return }

                        if self.sysResampler == nil {
                            self.sysResampler = Resampler16k(sourceRate: sr)
                        }
                        let pcm16k = self.sysResampler?.process(mono) ?? mono
                        let lvl = rmsLevel(pcm16k)
                        self.stateLock.lock()
                        self.lastSysLevel = lvl
                        self.stateLock.unlock()

                        self.sysWriter?.append(floatSamples: pcm16k)
                        self.sysTranscriber?.append(samples16k: pcm16k)
                    }
                }
                if tap.start() {
                    self.sysTap = tap
                } else {
                    emitJSON(["type": "status", "message": "System audio tap unavailable; recording microphone only."])
                }
            }
        }

        let levelTimer = DispatchSource.makeTimerSource(queue: DispatchQueue.global())
        levelTimer.schedule(deadline: .now() + 0.1, repeating: 0.1)
        levelTimer.setEventHandler { [weak self] in
            guard let self = self else { return }
            self.stateLock.lock()
            let stopped = self.stopped
            let paused = self.paused
            let mic = self.lastMicLevel
            let sys = self.lastSysLevel
            self.stateLock.unlock()
            if stopped || paused { return }
            emitJSON([
                "type": "level",
                "mic": Double(mic),
                "sys": Double(sys),
                "elapsed_ms": self.currentElapsedMs(),
            ])
        }
        levelTimer.resume()

        // Run blocking stdin read loop on a dedicated OS thread (not the Swift cooperative pool).
        let stopSem = DispatchSemaphore(value: 0)
        Thread.detachNewThread { [weak self] in
            while let line = readLine() {
                guard let self = self else { break }
                let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !trimmed.isEmpty,
                      let data = trimmed.data(using: .utf8),
                      let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                      let cmd = obj["cmd"] as? String else { continue }
                if cmd == "pause" {
                    self.stateLock.lock()
                    if !self.paused {
                        self.accumulatedMs += UInt64(max(0, Date().timeIntervalSince(self.segmentStart) * 1000.0))
                        self.paused = true
                    }
                    self.stateLock.unlock()
                } else if cmd == "resume" {
                    self.stateLock.lock()
                    if self.paused {
                        self.segmentStart = Date()
                        self.paused = false
                    }
                    self.stateLock.unlock()
                } else if cmd == "stop" {
                    break
                }
            }
            stopSem.signal()
        }
        stopSem.wait()

        let finalMs = currentElapsedMs()
        stateLock.lock()
        stopped = true
        stateLock.unlock()
        levelTimer.cancel()

        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        if #available(macOS 14.2, *), let tap = sysTap as? SystemAudioTap {
            tap.stop()
        }
        // Drain pending non-RT audio processing blocks before closing WAVs and transcribers.
        micQueue.sync {}
        sysQueue.sync {}
        micTranscriber?.stop()
        sysTranscriber?.stop()
        micWriter.finish()
        sysWriter?.finish()

        emitJSON(["type": "stopped", "duration_ms": finalMs])
    }
}

// MARK: - Post-Recording On-Device WAV File Transcription (macOS 26+ SDK)

private func wavHasSignal(path: String) -> Bool {
    guard let file = try? AVAudioFile(forReading: URL(fileURLWithPath: path)),
          file.length > 1600 else {
        return false
    }
    let fmt = file.processingFormat
    let chunkFrames: AVAudioFrameCount = 8192
    guard let buf = AVAudioPCMBuffer(pcmFormat: fmt, frameCapacity: chunkFrames) else {
        return false
    }
    var maxAbs: Float = 0
    while file.framePosition < file.length {
        do {
            try file.read(into: buf)
        } catch {
            break
        }
        let n = Int(buf.frameLength)
        if n == 0 { break }
        if let ch = buf.floatChannelData?[0] {
            for i in 0..<n {
                let a = abs(ch[i])
                if a > maxAbs { maxAbs = a }
            }
        }
        if maxAbs > 0.002 {
            return true
        }
    }
    return maxAbs > 0.002
}

#if compiler(>=6.2)
@available(macOS 26.0, *)
private func transcribeWavFile(path: String, channel: Int) async -> [[String: Any]] {
    guard FileManager.default.fileExists(atPath: path), wavHasSignal(path: path) else {
        return []
    }
    do {
        let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale.current)
            ?? Locale(identifier: "en_US")
        let transcriber = SpeechTranscriber(locale: locale, preset: .transcription)
        let analyzer = SpeechAnalyzer(modules: [transcriber])

        let resultsTask = Task<[[String: Any]], Error> {
            var segs: [[String: Any]] = []
            for try await res in transcriber.results {
                guard res.isFinal else { continue }
                let text = String(res.text.characters)
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                guard !text.isEmpty else { continue }
                let startSec = res.range.start.seconds
                let durSec = res.range.duration.seconds
                let startMs = startSec.isFinite && startSec >= 0 ? UInt64(startSec * 1000.0) : 0
                let endSec = startSec + max(0.0, durSec)
                let endMs = endSec.isFinite && endSec >= 0 ? max(startMs + 250, UInt64(endSec * 1000.0)) : startMs + 500
                segs.append([
                    "channel": channel,
                    "start_ms": startMs,
                    "end_ms": endMs,
                    "text": text,
                ])
            }
            return segs
        }

        let file = try AVAudioFile(forReading: URL(fileURLWithPath: path))
        if let lastSample = try await analyzer.analyzeSequence(from: file) {
            try await analyzer.finalizeAndFinish(through: lastSample)
        } else {
            await analyzer.cancelAndFinishNow()
        }
        return try await resultsTask.value
    } catch {
        return []
    }
}
#endif

private func runTranscribe(micWav: String?, sysWav: String?) async -> Int32 {
    #if compiler(>=6.2)
    if #available(macOS 26.0, *) {
        var all: [[String: Any]] = []
        if let mic = micWav, !mic.isEmpty {
            all.append(contentsOf: await transcribeWavFile(path: mic, channel: 0))
        }
        if let sys = sysWav, !sys.isEmpty {
            all.append(contentsOf: await transcribeWavFile(path: sys, channel: 1))
        }
        all.sort { a, b in
            let sa = a["start_ms"] as? UInt64 ?? 0
            let sb = b["start_ms"] as? UInt64 ?? 0
            return sa < sb
        }
        emitJSON(["segments": all])
        return 0
    }
    #endif
    return 2
}

// MARK: - On-Device FoundationModels Adaptive Note Extraction

struct ExtractInput: Decodable {
    struct Segment: Decodable {
        let text: String
    }
    let manual_notes: [String]
    let segments: [Segment]
}

#if canImport(FoundationModels)
@available(macOS 26.0, *)
@Generable
struct NoteSection {
    @Guide(description: "Short natural topic heading (2 to 5 words) reflecting what was discussed or a topic from the user's manual notes. Avoid generic titles like 'Key Takeaways' or 'Summary'.")
    var heading: String
    @Guide(description: "1 to 4 concise, factual bullets in plain prose. Capture only concrete facts, decisions, or points actually stated. Never use meta-commentary like 'The speaker said'. Never include IDs, brackets, or timestamps.")
    var bullets: [String]
}

@available(macOS 26.0, *)
@Generable
struct AdaptiveMeetingNotes {
    @Guide(description: "Natural topic sections organizing the real discussion. Use 0 sections if there is no substantive content, 1 to 2 sections for a short discussion, and up to 5 sections for a full meeting.")
    var sections: [NoteSection]
    @Guide(description: "Only explicit follow-up commitments stated in the transcript, written as concise tasks without speaker prefixes. Leave empty if none were actually committed.")
    var action_items: [String]
}

@available(macOS 26.0, *)
@Generable
struct ChunkTakeaways {
    @Guide(description: "2 to 5 concise, factual bullet points capturing key facts, decisions, and topics discussed in this excerpt. Write directly in plain prose, never 'The speaker said'. Leave empty if this excerpt has no real substance.")
    var bullets: [String]
    @Guide(description: "Only explicit follow-up commitments stated in this excerpt, written as concise tasks without speaker prefixes. Leave empty if none.")
    var action_items: [String]
}

private let singlePassMaxChars = 8_000
private let chunkTargetChars = 7_500
private let maxMapChunks = 12
private let synthesisInputMaxChars = 7_500

/// Split non-empty transcript lines into chronological chunks of at most `chunkChars` characters,
/// capping total chunk count at `maxChunks` (sampling evenly across the full timeline if a
/// multi-hour meeting exceeds `maxChunks * chunkChars`).
private func chunkTranscriptLines(
    _ lines: [String],
    chunkChars: Int = chunkTargetChars,
    maxChunks: Int = maxMapChunks
) -> [String] {
    var rawChunks: [String] = []
    var currentLines: [String] = []
    var currentLen = 0

    func flushCurrent() {
        if !currentLines.isEmpty {
            rawChunks.append(currentLines.joined(separator: "\n"))
            currentLines.removeAll(keepingCapacity: true)
            currentLen = 0
        }
    }

    for line in lines {
        if line.count > chunkChars {
            flushCurrent()
            var start = line.startIndex
            while start < line.endIndex {
                let end = line.index(start, offsetBy: chunkChars, limitedBy: line.endIndex) ?? line.endIndex
                let slice = String(line[start..<end]).trimmingCharacters(in: .whitespacesAndNewlines)
                if !slice.isEmpty {
                    rawChunks.append(slice)
                }
                start = end
            }
            continue
        }

        let addedLen = currentLines.isEmpty ? line.count : (line.count + 1)
        if currentLen + addedLen > chunkChars && !currentLines.isEmpty {
            flushCurrent()
        }
        currentLines.append(line)
        currentLen += currentLines.count == 1 ? line.count : (line.count + 1)
    }
    flushCurrent()

    guard rawChunks.count > maxChunks, maxChunks >= 2 else {
        return rawChunks
    }

    var sampled: [String] = []
    sampled.reserveCapacity(maxChunks)
    for i in 0..<maxChunks {
        let idx = (i * (rawChunks.count - 1)) / (maxChunks - 1)
        sampled.append(rawChunks[idx])
    }
    return sampled
}

/// Join per-chunk takeaway blocks while guaranteeing total length stays within `maxChars`
/// and every chronological chunk keeps a fair budget if trimming is needed.
private func boundedJoinedBlocks(_ blocks: [String], maxChars: Int) -> String {
    let joined = blocks.joined(separator: "\n\n")
    if joined.count <= maxChars || blocks.isEmpty {
        return joined
    }
    let separatorBudget = max(0, (blocks.count - 1) * 2)
    let perBlockBudget = max(120, (maxChars - separatorBudget) / blocks.count)
    let trimmedBlocks: [String] = blocks.map { block in
        if block.count <= perBlockBudget {
            return block
        }
        var keptLines: [String] = []
        var len = 0
        for line in block.split(separator: "\n", omittingEmptySubsequences: false) {
            let s = String(line)
            let add = keptLines.isEmpty ? s.count : s.count + 1
            if len + add > perBlockBudget {
                if keptLines.isEmpty {
                    keptLines.append(String(s.prefix(perBlockBudget)))
                }
                break
            }
            keptLines.append(s)
            len += add
        }
        return keptLines.joined(separator: "\n")
    }
    return String(trimmedBlocks.joined(separator: "\n\n").prefix(maxChars))
}

@available(macOS 26.0, *)
private func extractNotesFoundationModels(
    manualNotes: [String],
    segments: [ExtractInput.Segment]
) async throws -> AdaptiveMeetingNotes {
    let lines = segments
        .map { $0.text.trimmingCharacters(in: .whitespacesAndNewlines) }
        .filter { !$0.isEmpty }
    let fullTranscript = lines.joined(separator: "\n")
    if fullTranscript.isEmpty {
        return AdaptiveMeetingNotes(sections: [], action_items: [])
    }

    let notesText = manualNotes.isEmpty
        ? "(none)"
        : String(manualNotes.map { "- \($0)" }.joined(separator: "\n").prefix(1_200))

    let systemInstructions = "You write crisp, natural meeting notes in plain prose. Never invent facts, never pad short conversations, and never write meta-commentary about 'the speaker'."

    // Fast path: transcripts up to 8,000 chars fit directly in one pass with zero extra calls.
    if fullTranscript.count <= singlePassMaxChars {
        let prompt = """
        Turn the conversation below into clean, concise meeting notes organized by natural topic.
        - If the user already wrote manual notes, organize and expand around those topics without repeating them word for word.
        - Write directly about the subject matter (for example "Move launch to Tuesday"), never meta-commentary ("The speaker discussed moving launch...").
        - Only add an action item when someone explicitly commits to doing a task. If none exist, return an empty action_items list.
        - If the transcript is just casual testing, greetings, or has no real substance, return empty sections and empty action_items.
        - Never include UUIDs, segment IDs, square brackets, or timestamps.

        User's existing notes on this page:
        \(notesText)

        Transcript:
        \(fullTranscript)
        """
        let session = LanguageModelSession(instructions: systemInstructions)
        let response = try await session.respond(to: prompt, generating: AdaptiveMeetingNotes.self)
        return response.content
    }

    // Hierarchical map-reduce path for long meetings (> 8,000 chars):
    // 1. Map: extract concise takeaways & explicit action items per ~7,500-char chunk using
    //    a fresh LanguageModelSession per chunk so context never accumulates past 4,096 tokens.
    let chunks = chunkTranscriptLines(lines, chunkChars: chunkTargetChars, maxChunks: maxMapChunks)
    var chunkSummaries: [String] = []
    var candidateActions: [String] = []
    var succeededChunks = 0

    for (idx, chunkText) in chunks.enumerated() {
        let chunkPrompt = """
        Extract concise factual takeaways and explicit follow-up action items from part \(idx + 1) of \(chunks.count) of a longer meeting transcript.
        - Capture concrete facts, decisions, numbers, and key discussion points in plain prose.
        - Never write meta-commentary like "The speaker said" or "In this excerpt".
        - Only add an action item when someone explicitly commits to a task.
        - Never include UUIDs, segment IDs, square brackets, or timestamps.

        Transcript excerpt (part \(idx + 1) of \(chunks.count)):
        \(chunkText)
        """
        do {
            let chunkSession = LanguageModelSession(instructions: systemInstructions)
            let res = try await chunkSession.respond(to: chunkPrompt, generating: ChunkTakeaways.self)
            succeededChunks += 1
            let cleanBullets = res.content.bullets
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
            if !cleanBullets.isEmpty {
                let block = "Part \(idx + 1):\n" + cleanBullets.map { "- \($0)" }.joined(separator: "\n")
                chunkSummaries.append(block)
            }
            for item in res.content.action_items {
                let trimmed = item.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmed.isEmpty {
                    candidateActions.append(trimmed)
                }
            }
        } catch {
            continue
        }
    }

    if succeededChunks == 0 {
        throw NSError(domain: "MossAudioHelper", code: 2, userInfo: [
            NSLocalizedDescriptionKey: "All map chunks failed during long-meeting extraction.",
        ])
    }

    if chunkSummaries.isEmpty && candidateActions.isEmpty {
        return AdaptiveMeetingNotes(sections: [], action_items: [])
    }

    // 2. Reduce: synthesize all chronological chunk takeaways + user's manual notes in one
    //    fresh LanguageModelSession producing unified, deduplicated AdaptiveMeetingNotes.
    let combinedTakeaways = boundedJoinedBlocks(chunkSummaries, maxChars: synthesisInputMaxChars)
    let combinedActions = candidateActions.isEmpty
        ? "(none)"
        : String(candidateActions.map { "- \($0)" }.joined(separator: "\n").prefix(1_500))

    let synthesisPrompt = """
    Synthesize the chronological meeting takeaways and candidate action items below into clean, unified meeting notes organized by natural topic.
    - Merge related points from different parts of the meeting and remove duplicates.
    - If the user already wrote manual notes, organize and expand around those topics without repeating them word for word.
    - Write directly about the subject matter in crisp plain prose, never meta-commentary ("The speaker discussed..." or "In part 2...").
    - Deduplicate action_items and keep only real, explicit commitments. Leave action_items empty if none were actually committed.
    - Never include UUIDs, segment IDs, part numbers, square brackets, or timestamps.

    User's existing notes on this page:
    \(notesText)

    Chronological takeaways from the meeting:
    \(combinedTakeaways)

    Candidate action items from the meeting:
    \(combinedActions)
    """

    let synthesisSession = LanguageModelSession(instructions: systemInstructions)
    let finalResponse = try await synthesisSession.respond(to: synthesisPrompt, generating: AdaptiveMeetingNotes.self)
    return finalResponse.content
}
#endif

private func runExtract() async -> Int32 {
    let stdinData = FileHandle.standardInput.readDataToEndOfFile()
    guard let input = try? JSONDecoder().decode(ExtractInput.self, from: stdinData),
          !input.segments.isEmpty else {
        return 2
    }

    #if canImport(FoundationModels)
    if #available(macOS 26.0, *) {
        guard case .available = SystemLanguageModel.default.availability else {
            return 2
        }
        do {
            let notes = try await extractNotesFoundationModels(
                manualNotes: input.manual_notes,
                segments: input.segments
            )
            let out: [String: Any] = [
                "sections": notes.sections.map {
                    ["heading": $0.heading, "bullets": $0.bullets]
                },
                "action_items": notes.action_items,
            ]
            emitJSON(out)
            return 0
        } catch {
            return 2
        }
    }
    #endif
    return 2
}

// MARK: - CLI Entry Point

@main
struct MossAudioHelperMain {
    static func main() async {
        let args = CommandLine.arguments
        guard args.count >= 2 else {
            exit(1)
        }
        switch args[1] {
        case "record":
            var source = "both"
            var micWav = "/tmp/moss-mic.wav"
            var sysWav = "/tmp/moss-sys.wav"
            var i = 2
            while i + 1 < args.count {
                switch args[i] {
                case "--source": source = args[i + 1]
                case "--mic-wav": micWav = args[i + 1]
                case "--sys-wav": sysWav = args[i + 1]
                default: break
                }
                i += 2
            }
            let runner = RecorderRunner(source: source, micPath: micWav, sysPath: sysWav)
            runner.run()
        case "transcribe":
            var micWav: String? = nil
            var sysWav: String? = nil
            var i = 2
            while i + 1 < args.count {
                switch args[i] {
                case "--mic-wav": micWav = args[i + 1]
                case "--sys-wav": sysWav = args[i + 1]
                default: break
                }
                i += 2
            }
            let code = await runTranscribe(micWav: micWav, sysWav: sysWav)
            exit(code)
        case "extract":
            let code = await runExtract()
            exit(code)
        default:
            exit(1)
        }
    }
}
