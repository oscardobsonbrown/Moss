@preconcurrency import AVFoundation
import UIKit

/// Native camera QR scanner for pairing an iPhone with a Mac Moss vault (`moss-sync://v1?...`).
public final class SyncQRScannerViewController: UIViewController {
    public var onScanPairingURI: ((String) -> Void)?
    public var onRequestManualEntry: (() -> Void)?

    private var captureSession: AVCaptureSession?
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var didFinish = false
    private let metadataDelegateProxy = QRMetadataProxy()

    private let statusLabel: UILabel = {
        let lbl = UILabel()
        lbl.translatesAutoresizingMaskIntoConstraints = false
        lbl.text = "Point your camera at the QR code in Moss Settings → Sync on your Mac."
        lbl.font = MossTheme.uiFont(size: 14.5, weight: .medium)
        lbl.textColor = .white
        lbl.textAlignment = .center
        lbl.numberOfLines = 0
        return lbl
    }()

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        metadataDelegateProxy.onValue = { [weak self] raw in
            Task { @MainActor in
                self?.handleScannedString(raw)
            }
        }
        setupChrome()
        requestCameraAndStart()
    }

    public override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
    }

    public override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        stopSession()
    }

    private func setupChrome() {
        let closeBtn = UIButton(type: .system)
        closeBtn.translatesAutoresizingMaskIntoConstraints = false
        var closeCfg = UIButton.Configuration.filled()
        closeCfg.title = "Cancel"
        closeCfg.baseBackgroundColor = UIColor.black.withAlphaComponent(0.6)
        closeCfg.baseForegroundColor = .white
        closeCfg.cornerStyle = .capsule
        closeBtn.configuration = closeCfg
        closeBtn.addAction(UIAction { [weak self] _ in
            self?.dismiss(animated: true)
        }, for: .touchUpInside)

        let manualBtn = UIButton(type: .system)
        manualBtn.translatesAutoresizingMaskIntoConstraints = false
        var manualCfg = UIButton.Configuration.filled()
        manualCfg.title = "Paste pairing link instead"
        manualCfg.baseBackgroundColor = UIColor.white.withAlphaComponent(0.18)
        manualCfg.baseForegroundColor = .white
        manualCfg.cornerStyle = .capsule
        manualBtn.configuration = manualCfg
        manualBtn.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            let callback = self.onRequestManualEntry
            self.dismiss(animated: true) {
                callback?()
            }
        }, for: .touchUpInside)

        let reticle = UIView()
        reticle.translatesAutoresizingMaskIntoConstraints = false
        reticle.layer.borderColor = UIColor.white.withAlphaComponent(0.85).cgColor
        reticle.layer.borderWidth = 2.0
        reticle.layer.cornerRadius = 18
        reticle.isUserInteractionEnabled = false

        view.addSubview(reticle)
        view.addSubview(closeBtn)
        view.addSubview(statusLabel)
        view.addSubview(manualBtn)

        NSLayoutConstraint.activate([
            closeBtn.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 14),
            closeBtn.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),

            reticle.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            reticle.centerYAnchor.constraint(equalTo: view.centerYAnchor, constant: -24),
            reticle.widthAnchor.constraint(equalToConstant: 240),
            reticle.heightAnchor.constraint(equalToConstant: 240),

            statusLabel.topAnchor.constraint(equalTo: reticle.bottomAnchor, constant: 24),
            statusLabel.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 28),
            statusLabel.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -28),

            manualBtn.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -20),
            manualBtn.centerXAnchor.constraint(equalTo: view.centerXAnchor)
        ])
    }

    private func requestCameraAndStart() {
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            startSession()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                Task { @MainActor in
                    if granted {
                        self?.startSession()
                    } else {
                        self?.statusLabel.text = "Camera access is off. Enable camera in iOS Settings or paste the pairing link below."
                    }
                }
            }
        default:
            statusLabel.text = "Camera access is off. Enable camera in iOS Settings or paste the pairing link below."
        }
    }

    private func startSession() {
        let session = AVCaptureSession()
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input)
        else {
            statusLabel.text = "Camera unavailable on this device. Use “Paste pairing link instead” below."
            return
        }
        session.addInput(input)

        let output = AVCaptureMetadataOutput()
        guard session.canAddOutput(output) else { return }
        session.addOutput(output)
        output.setMetadataObjectsDelegate(metadataDelegateProxy, queue: DispatchQueue.global(qos: .userInitiated))
        output.metadataObjectTypes = [.qr]

        let preview = AVCaptureVideoPreviewLayer(session: session)
        preview.videoGravity = .resizeAspectFill
        preview.frame = view.bounds
        view.layer.insertSublayer(preview, at: 0)

        self.captureSession = session
        self.previewLayer = preview
        DispatchQueue.global(qos: .userInitiated).async {
            session.startRunning()
        }
    }

    private func stopSession() {
        let session = captureSession
        captureSession = nil
        if let session, session.isRunning {
            DispatchQueue.global(qos: .userInitiated).async {
                session.stopRunning()
            }
        }
    }

    private func handleScannedString(_ raw: String) {
        guard !didFinish else { return }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("moss-sync://v1?") else {
            statusLabel.text = "That QR code is not a Moss sync pairing link."
            return
        }
        didFinish = true
        stopSession()
        MossHaptics.success()
        let callback = onScanPairingURI
        dismiss(animated: true) {
            callback?(trimmed)
        }
    }
}

private nonisolated final class QRMetadataProxy: NSObject, AVCaptureMetadataOutputObjectsDelegate, @unchecked Sendable {
    var onValue: (@Sendable (String) -> Void)?

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard let obj = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              obj.type == .qr,
              let value = obj.stringValue
        else { return }
        onValue?(value)
    }
}
