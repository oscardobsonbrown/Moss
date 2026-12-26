import MapKit
import UIKit

// MARK: - 5. Calendar View

public final class MossCalendarViewRenderer: UIView {
    private var data: DatabaseViewData
    private let actions: DatabaseViewActions
    private let startWeekOnMonday: Bool

    private var displayedMonth: Date
    private var selectedDayString: String?

    private let scrollView = UIScrollView()
    private let rootStack = UIStackView()

    public init(data: DatabaseViewData, actions: DatabaseViewActions, startWeekOnMonday: Bool = true) {
        self.data = data
        self.actions = actions
        self.startWeekOnMonday = startWeekOnMonday
        let cal = Calendar.current
        self.displayedMonth = cal.date(from: DateComponents(year: 2026, month: 12, day: 1)) ?? Date()
        super.init(frame: .zero)

        scrollView.translatesAutoresizingMaskIntoConstraints = false
        rootStack.axis = .vertical
        rootStack.spacing = 12
        rootStack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(scrollView)
        scrollView.addSubview(rootStack)
        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),
            rootStack.topAnchor.constraint(equalTo: scrollView.topAnchor, constant: 8),
            rootStack.leadingAnchor.constraint(equalTo: scrollView.leadingAnchor, constant: 14),
            rootStack.trailingAnchor.constraint(equalTo: scrollView.trailingAnchor, constant: -14),
            rootStack.bottomAnchor.constraint(equalTo: scrollView.bottomAnchor, constant: -110),
            rootStack.widthAnchor.constraint(equalTo: scrollView.widthAnchor, constant: -28)
        ])
        rebuild()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public func update(_ newData: DatabaseViewData) {
        self.data = newData
        rebuild()
    }

    private func rebuild() {
        rootStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let cal = Calendar.current
        let df = DateFormatter()
        df.dateFormat = "MMMM yyyy"

        // Month Header
        let navRow = UIStackView()
        navRow.axis = .horizontal
        navRow.alignment = .center
        let monthLbl = UILabel()
        monthLbl.text = df.string(from: displayedMonth)
        monthLbl.font = MossTheme.uiFont(size: 16.5, weight: .semibold)
        monthLbl.textColor = MossTheme.ink
        let prevBtn = UIButton(type: .system)
        prevBtn.setImage(MossIcons.phosphor("caret-left", size: 17), for: .normal)
        prevBtn.tintColor = MossTheme.ink
        prevBtn.addAction(UIAction { [weak self] _ in
            guard let self, let d = cal.date(byAdding: .month, value: -1, to: self.displayedMonth) else { return }
            self.displayedMonth = d
            self.rebuild()
        }, for: .touchUpInside)
        let nextBtn = UIButton(type: .system)
        nextBtn.setImage(MossIcons.phosphor("caret-right", size: 17), for: .normal)
        nextBtn.tintColor = MossTheme.ink
        nextBtn.addAction(UIAction { [weak self] _ in
            guard let self, let d = cal.date(byAdding: .month, value: 1, to: self.displayedMonth) else { return }
            self.displayedMonth = d
            self.rebuild()
        }, for: .touchUpInside)
        navRow.addArrangedSubview(monthLbl)
        navRow.addArrangedSubview(UIView())
        navRow.addArrangedSubview(prevBtn)
        navRow.addArrangedSubview(nextBtn)
        rootStack.addArrangedSubview(navRow)

        // Weekday labels
        let days = startWeekOnMonday ? ["M", "T", "W", "T", "F", "S", "S"] : ["S", "M", "T", "W", "T", "F", "S"]
        let wkRow = UIStackView()
        wkRow.axis = .horizontal
        wkRow.distribution = .fillEqually
        for d in days {
            let lbl = UILabel()
            lbl.text = d
            lbl.textAlignment = .center
            lbl.font = MossTheme.uiFont(size: 11.5, weight: .semibold)
            lbl.textColor = MossTheme.mutedInk
            wkRow.addArrangedSubview(lbl)
        }
        rootStack.addArrangedSubview(wkRow)

        // Group events by yyyy-MM-dd
        let events = data.calendarEvents ?? []
        let byDay = Dictionary(grouping: events, by: \.date)

        let comps = cal.dateComponents([.year, .month], from: displayedMonth)
        let firstOfMonth = cal.date(from: comps) ?? displayedMonth
        let range = cal.range(of: .day, in: .month, for: firstOfMonth) ?? 1..<31
        let weekday = cal.component(.weekday, from: firstOfMonth) // 1 = Sun
        let leadingEmpty = startWeekOnMonday ? ((weekday + 5) % 7) : (weekday - 1)

        var cells: [Int?] = Array(repeating: nil, count: leadingEmpty) + range.map { Optional($0) }
        while cells.count % 7 != 0 { cells.append(nil) }

        let gridBox = UIStackView()
        gridBox.axis = .vertical
        gridBox.spacing = 4
        let yr = comps.year ?? 2026
        let mo = comps.month ?? 12

        for rowStart in stride(from: 0, to: cells.count, by: 7) {
            let row = UIStackView()
            row.axis = .horizontal
            row.spacing = 4
            row.distribution = .fillEqually
            for idx in rowStart..<(rowStart + 7) {
                let cellBtn = UIButton(type: .custom)
                cellBtn.layer.cornerRadius = 8
                cellBtn.heightAnchor.constraint(equalToConstant: 46).isActive = true
                if let day = cells[idx] {
                    let key = String(format: "%04d-%02d-%02d", yr, mo, day)
                    let dayEvents = byDay[key] ?? []
                    let isSelected = selectedDayString == key
                    cellBtn.backgroundColor = isSelected ? MossTheme.accent.withAlphaComponent(0.22) : MossTheme.card
                    cellBtn.layer.borderWidth = isSelected ? 1.5 : 0.5
                    cellBtn.layer.borderColor = isSelected ? MossTheme.accent.cgColor : MossTheme.hairline.cgColor

                    let numLbl = UILabel()
                    numLbl.text = "\(day)"
                    numLbl.font = MossTheme.uiFont(size: 13, weight: dayEvents.isEmpty ? .regular : .semibold)
                    numLbl.textColor = isSelected ? MossTheme.accent : MossTheme.ink
                    numLbl.translatesAutoresizingMaskIntoConstraints = false
                    cellBtn.addSubview(numLbl)
                    NSLayoutConstraint.activate([
                        numLbl.topAnchor.constraint(equalTo: cellBtn.topAnchor, constant: 6),
                        numLbl.centerXAnchor.constraint(equalTo: cellBtn.centerXAnchor)
                    ])
                    if !dayEvents.isEmpty {
                        let dotStack = UIStackView()
                        dotStack.axis = .horizontal
                        dotStack.spacing = 3
                        dotStack.translatesAutoresizingMaskIntoConstraints = false
                        for ev in dayEvents.prefix(3) {
                            let dot = UIView()
                            dot.backgroundColor = MossTheme.optionDot(ev.color)
                            dot.layer.cornerRadius = 2.5
                            dot.widthAnchor.constraint(equalToConstant: 5).isActive = true
                            dot.heightAnchor.constraint(equalToConstant: 5).isActive = true
                            dotStack.addArrangedSubview(dot)
                        }
                        cellBtn.addSubview(dotStack)
                        NSLayoutConstraint.activate([
                            dotStack.bottomAnchor.constraint(equalTo: cellBtn.bottomAnchor, constant: -6),
                            dotStack.centerXAnchor.constraint(equalTo: cellBtn.centerXAnchor)
                        ])
                    }
                    cellBtn.addAction(UIAction { [weak self] _ in
                        MossHaptics.tick()
                        self?.selectedDayString = (self?.selectedDayString == key) ? nil : key
                        self?.rebuild()
                    }, for: .touchUpInside)
                }
                row.addArrangedSubview(cellBtn)
            }
            gridBox.addArrangedSubview(row)
        }
        rootStack.addArrangedSubview(gridBox)

        // Event agenda below calendar
        let shownEvents = selectedDayString.map { byDay[$0] ?? [] } ?? events
        let agendaHdr = UILabel()
        agendaHdr.text = selectedDayString.map { "Scheduled on \($0)" } ?? "Scheduled items (\(shownEvents.count))"
        agendaHdr.font = MossTheme.uiFont(size: 13, weight: .semibold)
        agendaHdr.textColor = MossTheme.secondaryInk
        rootStack.addArrangedSubview(agendaHdr)

        for ev in shownEvents {
            let rowBtn = UIButton(type: .system)
            var cfg = UIButton.Configuration.filled()
            cfg.baseBackgroundColor = MossTheme.card
            cfg.baseForegroundColor = MossTheme.ink
            cfg.cornerStyle = .fixed
            cfg.background.cornerRadius = 10
            cfg.background.strokeColor = MossTheme.hairline
            cfg.background.strokeWidth = 1
            cfg.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 12, bottom: 10, trailing: 12)
            var attr = AttributedString("\(ev.title)")
            attr.font = MossTheme.uiFont(size: 14.5, weight: .medium)
            cfg.attributedTitle = attr
            var sub = AttributedString(ev.date)
            sub.font = MossTheme.uiFont(size: 12)
            sub.foregroundColor = MossTheme.secondaryInk
            cfg.attributedSubtitle = sub
            rowBtn.configuration = cfg
            rowBtn.contentHorizontalAlignment = .leading
            rowBtn.addAction(UIAction { [weak self] _ in
                MossHaptics.tap()
                self?.actions.onOpenRecord(ev.recordId)
            }, for: .touchUpInside)
            rootStack.addArrangedSubview(rowBtn)
        }
    }
}

// MARK: - 6. Timeline View (Sticky Left Name Column per D98 + Horizontally Scrolling Gantt Bars)

public final class MossTimelineViewRenderer: UIView {
    private var data: DatabaseViewData
    private let actions: DatabaseViewActions

    private let verticalScroll = UIScrollView()
    private let splitRow = UIView()
    private let stickyNamesStack = UIStackView()
    private let ganttScroll = UIScrollView()
    private let ganttCanvas = UIView()

    public init(data: DatabaseViewData, actions: DatabaseViewActions) {
        self.data = data
        self.actions = actions
        super.init(frame: .zero)
        setup()
        rebuild()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func setup() {
        verticalScroll.translatesAutoresizingMaskIntoConstraints = false
        splitRow.translatesAutoresizingMaskIntoConstraints = false
        stickyNamesStack.axis = .vertical
        stickyNamesStack.spacing = 0
        stickyNamesStack.translatesAutoresizingMaskIntoConstraints = false
        stickyNamesStack.backgroundColor = MossTheme.surface

        ganttScroll.translatesAutoresizingMaskIntoConstraints = false
        ganttScroll.showsHorizontalScrollIndicator = true
        ganttCanvas.translatesAutoresizingMaskIntoConstraints = false

        addSubview(verticalScroll)
        verticalScroll.addSubview(splitRow)
        splitRow.addSubview(stickyNamesStack)
        splitRow.addSubview(ganttScroll)
        ganttScroll.addSubview(ganttCanvas)

        let divider = UIView()
        divider.backgroundColor = MossTheme.hairline
        divider.translatesAutoresizingMaskIntoConstraints = false
        splitRow.addSubview(divider)

        NSLayoutConstraint.activate([
            verticalScroll.topAnchor.constraint(equalTo: topAnchor),
            verticalScroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            verticalScroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            verticalScroll.bottomAnchor.constraint(equalTo: bottomAnchor),

            splitRow.topAnchor.constraint(equalTo: verticalScroll.topAnchor),
            splitRow.leadingAnchor.constraint(equalTo: verticalScroll.leadingAnchor),
            splitRow.trailingAnchor.constraint(equalTo: verticalScroll.trailingAnchor),
            splitRow.bottomAnchor.constraint(equalTo: verticalScroll.bottomAnchor, constant: -110),
            splitRow.widthAnchor.constraint(equalTo: verticalScroll.widthAnchor),

            stickyNamesStack.topAnchor.constraint(equalTo: splitRow.topAnchor),
            stickyNamesStack.leadingAnchor.constraint(equalTo: splitRow.leadingAnchor),
            stickyNamesStack.bottomAnchor.constraint(equalTo: splitRow.bottomAnchor),
            stickyNamesStack.widthAnchor.constraint(equalToConstant: 136),

            divider.leadingAnchor.constraint(equalTo: stickyNamesStack.trailingAnchor),
            divider.topAnchor.constraint(equalTo: splitRow.topAnchor),
            divider.bottomAnchor.constraint(equalTo: splitRow.bottomAnchor),
            divider.widthAnchor.constraint(equalToConstant: 1),

            ganttScroll.topAnchor.constraint(equalTo: splitRow.topAnchor),
            ganttScroll.leadingAnchor.constraint(equalTo: divider.trailingAnchor),
            ganttScroll.trailingAnchor.constraint(equalTo: splitRow.trailingAnchor),
            ganttScroll.bottomAnchor.constraint(equalTo: splitRow.bottomAnchor),

            ganttCanvas.topAnchor.constraint(equalTo: ganttScroll.topAnchor),
            ganttCanvas.bottomAnchor.constraint(equalTo: ganttScroll.bottomAnchor),
            ganttCanvas.leadingAnchor.constraint(equalTo: ganttScroll.leadingAnchor),
            ganttCanvas.trailingAnchor.constraint(equalTo: ganttScroll.trailingAnchor),
            ganttCanvas.heightAnchor.constraint(equalTo: ganttScroll.heightAnchor)
        ])
    }

    public func update(_ newData: DatabaseViewData) {
        self.data = newData
        rebuild()
    }

    private func rebuild() {
        stickyNamesStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        ganttCanvas.subviews.forEach { $0.removeFromSuperview() }

        let items = data.timelineItems ?? []
        let dayWidth: CGFloat = 34
        let totalDays = 31
        let rowHeight: CGFloat = 44
        let headerHeight: CGFloat = 34
        let totalWidth = CGFloat(totalDays) * dayWidth

        // Sticky left header
        let nameHdr = UILabel()
        nameHdr.text = "  Name"
        nameHdr.font = MossTheme.uiFont(size: 12.5, weight: .semibold)
        nameHdr.textColor = MossTheme.secondaryInk
        nameHdr.heightAnchor.constraint(equalToConstant: headerHeight).isActive = true
        stickyNamesStack.addArrangedSubview(nameHdr)

        // Gantt date header (Dec 1..31)
        for day in 1...totalDays {
            let x = CGFloat(day - 1) * dayWidth
            let lbl = UILabel(frame: CGRect(x: x, y: 0, width: dayWidth, height: headerHeight))
            lbl.text = "\(day)"
            lbl.textAlignment = .center
            lbl.font = MossTheme.uiFont(size: 11.5, weight: .medium)
            lbl.textColor = MossTheme.mutedInk
            ganttCanvas.addSubview(lbl)

            let gridLine = UIView(frame: CGRect(x: x, y: headerHeight, width: 0.5, height: CGFloat(items.count) * rowHeight))
            gridLine.backgroundColor = MossTheme.hairline.withAlphaComponent(0.5)
            ganttCanvas.addSubview(gridLine)
        }

        for (idx, item) in items.enumerated() {
            let nameBtn = UIButton(type: .system)
            nameBtn.contentHorizontalAlignment = .leading
            var cfg = UIButton.Configuration.plain()
            cfg.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 10, bottom: 0, trailing: 8)
            cfg.baseForegroundColor = MossTheme.ink
            cfg.titleLineBreakMode = .byTruncatingTail
            var attr = AttributedString(item.title)
            attr.font = MossTheme.uiFont(size: 13, weight: .medium)
            cfg.attributedTitle = attr
            nameBtn.configuration = cfg
            nameBtn.titleLabel?.numberOfLines = 1
            nameBtn.titleLabel?.lineBreakMode = .byTruncatingTail
            nameBtn.clipsToBounds = true
            nameBtn.heightAnchor.constraint(equalToConstant: rowHeight).isActive = true
            nameBtn.addAction(UIAction { [weak self] _ in
                MossHaptics.tap()
                self?.actions.onOpenRecord(item.recordId)
            }, for: .touchUpInside)
            stickyNamesStack.addArrangedSubview(nameBtn)

            // Parse day of month for bar placement
            let startDay = dayNumber(from: item.startDate) ?? (1 + (idx * 2) % 20)
            let endDay = max(startDay + 2, dayNumber(from: item.endDate) ?? (startDay + 6))
            let barX = CGFloat(max(0, startDay - 1)) * dayWidth + 4
            let barW = max(72, CGFloat(min(totalDays, endDay) - max(1, startDay) + 1) * dayWidth - 8)
            let barY = headerHeight + CGFloat(idx) * rowHeight + 8

            let bar = UIButton(type: .custom)
            bar.frame = CGRect(x: barX, y: barY, width: barW, height: rowHeight - 16)
            var barCfg = UIButton.Configuration.filled()
            barCfg.baseBackgroundColor = MossTheme.optionBackground(item.color)
            barCfg.baseForegroundColor = MossTheme.optionInk(item.color)
            barCfg.cornerStyle = .fixed
            barCfg.background.cornerRadius = 7
            barCfg.contentInsets = NSDirectionalEdgeInsets(top: 6, leading: 7, bottom: 6, trailing: 7)
            barCfg.titleLineBreakMode = .byTruncatingTail
            var barAttr = AttributedString(item.title)
            barAttr.font = MossTheme.uiFont(size: 12, weight: .semibold)
            barCfg.attributedTitle = barAttr
            bar.configuration = barCfg
            bar.contentHorizontalAlignment = .leading
            bar.clipsToBounds = true
            bar.addAction(UIAction { [weak self] _ in
                MossHaptics.tap()
                self?.actions.onOpenRecord(item.recordId)
            }, for: .touchUpInside)
            ganttCanvas.addSubview(bar)
        }

        ganttCanvas.widthAnchor.constraint(equalToConstant: totalWidth).isActive = true
    }

    private func dayNumber(from iso: String?) -> Int? {
        guard let iso else { return nil }
        let parts = iso.split(separator: "-")
        guard parts.count == 3 else { return nil }
        return Int(parts[2])
    }
}

// MARK: - 7. Chart View (CoreGraphics Vertical Bar & Donut)

public final class MossChartViewRenderer: UIView {
    private var data: DatabaseViewData
    private let scrollView = UIScrollView()
    private let stack = UIStackView()
    private let seg = UISegmentedControl(items: ["Bar", "Donut"])
    private let canvasView = MossChartCanvasView()

    public init(data: DatabaseViewData) {
        self.data = data
        super.init(frame: .zero)
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        stack.axis = .vertical
        stack.spacing = 14
        stack.translatesAutoresizingMaskIntoConstraints = false
        seg.selectedSegmentIndex = 0
        seg.addAction(UIAction { [weak self] _ in
            MossHaptics.tick()
            self?.refreshChart()
        }, for: .valueChanged)

        addSubview(scrollView)
        scrollView.addSubview(stack)
        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.topAnchor.constraint(equalTo: scrollView.topAnchor, constant: 12),
            stack.leadingAnchor.constraint(equalTo: scrollView.leadingAnchor, constant: 16),
            stack.trailingAnchor.constraint(equalTo: scrollView.trailingAnchor, constant: -16),
            stack.bottomAnchor.constraint(equalTo: scrollView.bottomAnchor, constant: -110),
            stack.widthAnchor.constraint(equalTo: scrollView.widthAnchor, constant: -32)
        ])
        refreshChart()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public func update(_ newData: DatabaseViewData) {
        self.data = newData
        refreshChart()
    }

    private func refreshChart() {
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        stack.addArrangedSubview(seg)

        let points = data.chartPoints ?? []
        canvasView.configure(points: points, isDonut: seg.selectedSegmentIndex == 1)
        canvasView.heightAnchor.constraint(equalToConstant: 230).isActive = true
        stack.addArrangedSubview(canvasView)

        // Legend rows
        for pt in points {
            let row = UIView()
            row.backgroundColor = MossTheme.card
            row.layer.cornerRadius = 10
            row.layer.borderWidth = 1
            row.layer.borderColor = MossTheme.hairline.cgColor
            let dot = UIView()
            dot.backgroundColor = MossTheme.optionDot(pt.color)
            dot.layer.cornerRadius = 5
            dot.translatesAutoresizingMaskIntoConstraints = false
            let nameLbl = UILabel()
            nameLbl.text = "\(pt.label) (\(pt.count))"
            nameLbl.font = MossTheme.uiFont(size: 14.5, weight: .medium)
            nameLbl.textColor = MossTheme.ink
            nameLbl.translatesAutoresizingMaskIntoConstraints = false
            let valLbl = UILabel()
            valLbl.text = pt.formattedValue
            valLbl.font = MossTheme.uiFont(size: 14.5, weight: .semibold)
            valLbl.textColor = MossTheme.secondaryInk
            valLbl.translatesAutoresizingMaskIntoConstraints = false
            row.addSubview(dot)
            row.addSubview(nameLbl)
            row.addSubview(valLbl)
            NSLayoutConstraint.activate([
                row.heightAnchor.constraint(equalToConstant: 44),
                dot.leadingAnchor.constraint(equalTo: row.leadingAnchor, constant: 12),
                dot.centerYAnchor.constraint(equalTo: row.centerYAnchor),
                dot.widthAnchor.constraint(equalToConstant: 10),
                dot.heightAnchor.constraint(equalToConstant: 10),
                nameLbl.leadingAnchor.constraint(equalTo: dot.trailingAnchor, constant: 10),
                nameLbl.centerYAnchor.constraint(equalTo: row.centerYAnchor),
                valLbl.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
                valLbl.centerYAnchor.constraint(equalTo: row.centerYAnchor)
            ])
            stack.addArrangedSubview(row)
        }
    }
}

public final class MossChartCanvasView: UIView {
    private var points: [ChartPointPayload] = []
    private var isDonut = false

    public override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = MossTheme.card
        layer.cornerRadius = 14
        layer.cornerCurve = .continuous
        layer.borderWidth = 1
        layer.borderColor = MossTheme.hairline.cgColor
        clipsToBounds = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public func configure(points: [ChartPointPayload], isDonut: Bool) {
        self.points = points
        self.isDonut = isDonut
        setNeedsDisplay()
    }

    public override func draw(_ rect: CGRect) {
        guard let ctx = UIGraphicsGetCurrentContext(), !points.isEmpty else { return }
        if isDonut {
            let total = max(0.001, points.reduce(0) { $0 + max(0, $1.value) })
            let center = CGPoint(x: rect.midX, y: rect.midY)
            let radius = min(rect.width, rect.height) * 0.36
            var startAngle: CGFloat = -.pi / 2
            for pt in points {
                let sweep = CGFloat(max(0, pt.value) / total) * .pi * 2
                let path = UIBezierPath(
                    arcCenter: center,
                    radius: radius,
                    startAngle: startAngle,
                    endAngle: startAngle + sweep,
                    clockwise: true
                )
                path.lineWidth = 28
                MossTheme.optionDot(pt.color).setStroke()
                path.stroke()
                startAngle += sweep
            }
            return
        }

        // Vertical Bars
        let maxVal = max(0.001, points.map(\.value).max() ?? 1)
        let pad: CGFloat = 20
        let bottomY = rect.height - 34
        let topY: CGFloat = 24
        let chartH = bottomY - topY
        let count = CGFloat(points.count)
        let gap: CGFloat = 12
        let barW = max(18, (rect.width - pad * 2 - gap * (count - 1)) / count)

        for (i, pt) in points.enumerated() {
            let x = pad + CGFloat(i) * (barW + gap)
            let h = max(6, CGFloat(pt.value / maxVal) * chartH)
            let barRect = CGRect(x: x, y: bottomY - h, width: barW, height: h)
            let path = UIBezierPath(roundedRect: barRect, cornerRadius: 6)
            MossTheme.optionDot(pt.color).setFill()
            path.fill()

            let attrs: [NSAttributedString.Key: Any] = [
                .font: MossTheme.uiFont(size: 11, weight: .medium),
                .foregroundColor: MossTheme.secondaryInk
            ]
            let lbl = String(pt.label.prefix(8)) as NSString
            let sz = lbl.size(withAttributes: attrs)
            lbl.draw(at: CGPoint(x: x + (barW - sz.width) / 2, y: bottomY + 8), withAttributes: attrs)
        }
        ctx.flush()
    }
}

// MARK: - 8. Feed View

public final class MossFeedViewRenderer: UIView, UITableViewDataSource, UITableViewDelegate {
    private var data: DatabaseViewData
    private var records: [MobileRecordRow]
    private var pendingDeletedId: String?
    private let actions: DatabaseViewActions
    private let tableView = UITableView(frame: .zero, style: .plain)

    public init(data: DatabaseViewData, actions: DatabaseViewActions) {
        self.data = data
        self.records = data.records
        self.actions = actions
        super.init(frame: .zero)
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorStyle = .none
        tableView.sectionHeaderTopPadding = 0
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 128
        tableView.contentInset = UIEdgeInsets(top: 8, left: 0, bottom: 110, right: 0)
        tableView.verticalScrollIndicatorInsets = UIEdgeInsets(top: 8, left: 0, bottom: 96, right: 0)
        tableView.dataSource = self
        tableView.delegate = self
        tableView.register(FeedCardCell.self, forCellReuseIdentifier: FeedCardCell.reuseId)
        addSubview(tableView)
        NSLayoutConstraint.activate([
            tableView.topAnchor.constraint(equalTo: topAnchor),
            tableView.leadingAnchor.constraint(equalTo: leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: bottomAnchor)
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public func update(_ newData: DatabaseViewData) {
        self.data = newData
        if let deletedId = pendingDeletedId,
           !newData.records.contains(where: { $0.id == deletedId }),
           newData.records.map(\.id) == records.map(\.id)
        {
            pendingDeletedId = nil
            records = newData.records
            return
        }
        pendingDeletedId = nil
        records = newData.records
        tableView.reloadData()
    }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        records.count
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        guard let cell = tableView.dequeueReusableCell(withIdentifier: FeedCardCell.reuseId, for: indexPath) as? FeedCardCell else {
            return UITableViewCell()
        }
        let rec = records[indexPath.row]
        let notes = data.database.properties.first(where: { $0.kind == .text })
            .flatMap { rec.cells[$0.id]?.display } ?? ""
        cell.configure(record: rec, notes: notes)
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        MossHaptics.tap()
        actions.onOpenRecord(records[indexPath.row].id)
    }

    public func tableView(
        _ tableView: UITableView,
        trailingSwipeActionsConfigurationForRowAt indexPath: IndexPath
    ) -> UISwipeActionsConfiguration? {
        guard indexPath.row < records.count else { return nil }
        let rec = records[indexPath.row]
        let deleteAction = UIContextualAction(style: .destructive, title: "Delete") { [weak self] _, _, completion in
            guard let self, let idx = self.records.firstIndex(where: { $0.id == rec.id }) else {
                completion(false)
                return
            }
            self.pendingDeletedId = rec.id
            self.records.remove(at: idx)
            self.tableView.deleteRows(at: [IndexPath(row: idx, section: 0)], with: .automatic)
            completion(true)
            self.actions.onDeleteRecord(rec.id)
        }
        deleteAction.image = MossIcons.phosphor("trash", size: 18)
        let config = UISwipeActionsConfiguration(actions: [deleteAction])
        config.performsFirstActionWithFullSwipe = true
        return config
    }
}

private final class FeedCardCell: UITableViewCell {
    static let reuseId = "FeedCardCell"
    private let metaLabel = UILabel()
    private let titleLabel = UILabel()
    private let bodyLabel = UILabel()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        backgroundColor = .clear
        contentView.backgroundColor = .clear
        selectionStyle = .none

        let card = UIView()
        card.backgroundColor = MossTheme.card
        card.layer.cornerRadius = 14
        card.layer.cornerCurve = .continuous
        card.layer.borderWidth = 1
        card.layer.borderColor = MossTheme.hairline.cgColor
        card.translatesAutoresizingMaskIntoConstraints = false

        metaLabel.font = MossTheme.uiFont(size: 12)
        metaLabel.textColor = MossTheme.mutedInk

        titleLabel.font = MossTheme.uiFont(size: 16, weight: .semibold)
        titleLabel.textColor = MossTheme.ink
        titleLabel.numberOfLines = 2

        bodyLabel.font = MossTheme.uiFont(size: 14)
        bodyLabel.textColor = MossTheme.secondaryInk
        bodyLabel.numberOfLines = 3

        let stack = UIStackView(arrangedSubviews: [metaLabel, titleLabel, bodyLabel])
        stack.axis = .vertical
        stack.spacing = 6
        stack.translatesAutoresizingMaskIntoConstraints = false

        card.addSubview(stack)
        contentView.addSubview(card)
        NSLayoutConstraint.activate([
            card.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 6),
            card.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -6),
            card.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 14),
            card.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -14),

            stack.topAnchor.constraint(equalTo: card.topAnchor, constant: 14),
            stack.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -14),
            stack.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 14),
            stack.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -14)
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func configure(record: MobileRecordRow, notes: String) {
        metaLabel.text = "Oscar · \(String(record.updatedAt.prefix(10)))"
        titleLabel.text = record.displayTitle
        bodyLabel.text = notes.isEmpty ? "Tap to open item details and notes." : notes
    }
}

// MARK: - 9. Map View (Native MKMapView + Interactive Pin Carousel)

public final class MossMapViewRenderer: UIView, MKMapViewDelegate {
    private var data: DatabaseViewData
    private let actions: DatabaseViewActions
    private let mapView = MKMapView()
    private let carousel = UIScrollView()
    private let cardStack = UIStackView()

    public init(data: DatabaseViewData, actions: DatabaseViewActions) {
        self.data = data
        self.actions = actions
        super.init(frame: .zero)

        mapView.translatesAutoresizingMaskIntoConstraints = false
        mapView.layer.cornerRadius = 14
        mapView.layer.cornerCurve = .continuous
        mapView.clipsToBounds = true
        mapView.delegate = self

        carousel.translatesAutoresizingMaskIntoConstraints = false
        carousel.showsHorizontalScrollIndicator = false
        cardStack.axis = .horizontal
        cardStack.spacing = 10
        cardStack.translatesAutoresizingMaskIntoConstraints = false

        addSubview(mapView)
        addSubview(carousel)
        carousel.addSubview(cardStack)

        NSLayoutConstraint.activate([
            mapView.topAnchor.constraint(equalTo: topAnchor, constant: 8),
            mapView.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            mapView.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
            mapView.bottomAnchor.constraint(equalTo: carousel.topAnchor, constant: -10),

            carousel.leadingAnchor.constraint(equalTo: leadingAnchor),
            carousel.trailingAnchor.constraint(equalTo: trailingAnchor),
            carousel.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -104),
            carousel.heightAnchor.constraint(equalToConstant: 82),

            cardStack.topAnchor.constraint(equalTo: carousel.topAnchor),
            cardStack.bottomAnchor.constraint(equalTo: carousel.bottomAnchor),
            cardStack.leadingAnchor.constraint(equalTo: carousel.leadingAnchor, constant: 14),
            cardStack.trailingAnchor.constraint(equalTo: carousel.trailingAnchor, constant: -14),
            cardStack.heightAnchor.constraint(equalTo: carousel.heightAnchor)
        ])
        rebuild()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public func update(_ newData: DatabaseViewData) {
        self.data = newData
        rebuild()
    }

    private func rebuild() {
        mapView.removeAnnotations(mapView.annotations)
        cardStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let pins = data.mapPins ?? []
        var annotations: [MKPointAnnotation] = []
        for pin in pins {
            let ann = MKPointAnnotation()
            ann.title = pin.title
            ann.subtitle = pin.address
            ann.coordinate = CLLocationCoordinate2D(latitude: pin.lat, longitude: pin.lng)
            annotations.append(ann)

            let card = UIButton(type: .system)
            var cfg = UIButton.Configuration.filled()
            cfg.baseBackgroundColor = MossTheme.card
            cfg.baseForegroundColor = MossTheme.ink
            cfg.cornerStyle = .fixed
            cfg.background.cornerRadius = 12
            cfg.background.strokeColor = MossTheme.hairline
            cfg.background.strokeWidth = 1
            cfg.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 12, bottom: 10, trailing: 12)
            var attr = AttributedString(pin.title)
            attr.font = MossTheme.uiFont(size: 13.5, weight: .semibold)
            cfg.attributedTitle = attr
            var sub = AttributedString(pin.address.isEmpty ? pin.subtitle : pin.address)
            sub.font = MossTheme.uiFont(size: 12)
            sub.foregroundColor = MossTheme.secondaryInk
            cfg.attributedSubtitle = sub
            card.configuration = cfg
            card.contentHorizontalAlignment = .leading
            card.widthAnchor.constraint(equalToConstant: 224).isActive = true
            card.addAction(UIAction { [weak self] _ in
                MossHaptics.tap()
                let region = MKCoordinateRegion(
                    center: CLLocationCoordinate2D(latitude: pin.lat, longitude: pin.lng),
                    latitudinalMeters: 8000,
                    longitudinalMeters: 8000
                )
                self?.mapView.setRegion(region, animated: true)
                self?.actions.onOpenRecord(pin.recordId)
            }, for: .touchUpInside)
            cardStack.addArrangedSubview(card)
        }
        mapView.addAnnotations(annotations)
        if !annotations.isEmpty {
            mapView.showAnnotations(annotations, animated: false)
        }
    }
}

// MARK: - 10. Dashboard View (KPI Metric Cards + Embedded Chart + Top Records)

public final class MossDashboardViewRenderer: UIView {
    private var data: DatabaseViewData
    private let actions: DatabaseViewActions
    private let scrollView = UIScrollView()
    private let stack = UIStackView()

    public init(data: DatabaseViewData, actions: DatabaseViewActions) {
        self.data = data
        self.actions = actions
        super.init(frame: .zero)
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        stack.axis = .vertical
        stack.spacing = 14
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(scrollView)
        scrollView.addSubview(stack)
        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.topAnchor.constraint(equalTo: scrollView.topAnchor, constant: 10),
            stack.leadingAnchor.constraint(equalTo: scrollView.leadingAnchor, constant: 14),
            stack.trailingAnchor.constraint(equalTo: scrollView.trailingAnchor, constant: -14),
            stack.bottomAnchor.constraint(equalTo: scrollView.bottomAnchor, constant: -110),
            stack.widthAnchor.constraint(equalTo: scrollView.widthAnchor, constant: -28)
        ])
        rebuild()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public func update(_ newData: DatabaseViewData) {
        self.data = newData
        rebuild()
    }

    private func rebuild() {
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let metrics = data.dashboardMetrics ?? []

        // 2-column KPI grid
        for rowStart in stride(from: 0, to: metrics.count, by: 2) {
            let row = UIStackView()
            row.axis = .horizontal
            row.spacing = 10
            row.distribution = .fillEqually
            for i in rowStart..<min(rowStart + 2, metrics.count) {
                row.addArrangedSubview(makeMetricCard(metrics[i]))
            }
            stack.addArrangedSubview(row)
        }

        // Breakdown chart
        if let pts = data.chartPoints, !pts.isEmpty {
            let hdr = UILabel()
            hdr.text = "Breakdown"
            hdr.font = MossTheme.uiFont(size: 13.5, weight: .semibold)
            hdr.textColor = MossTheme.secondaryInk
            stack.addArrangedSubview(hdr)

            let chart = MossChartCanvasView()
            chart.configure(points: pts, isDonut: false)
            chart.heightAnchor.constraint(equalToConstant: 190).isActive = true
            stack.addArrangedSubview(chart)
        }

        // Top records quick-jump
        let listHdr = UILabel()
        listHdr.text = "Recent items"
        listHdr.font = MossTheme.uiFont(size: 13.5, weight: .semibold)
        listHdr.textColor = MossTheme.secondaryInk
        stack.addArrangedSubview(listHdr)

        for rec in data.records.prefix(5) {
            let btn = UIButton(type: .system)
            var cfg = UIButton.Configuration.filled()
            cfg.baseBackgroundColor = MossTheme.card
            cfg.baseForegroundColor = MossTheme.ink
            cfg.cornerStyle = .fixed
            cfg.background.cornerRadius = 10
            cfg.background.strokeColor = MossTheme.hairline
            cfg.background.strokeWidth = 1
            cfg.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 12, bottom: 10, trailing: 12)
            var attr = AttributedString(rec.displayTitle)
            attr.font = MossTheme.uiFont(size: 14.5, weight: .medium)
            cfg.attributedTitle = attr
            btn.configuration = cfg
            btn.contentHorizontalAlignment = .leading
            btn.addAction(UIAction { [weak self] _ in
                MossHaptics.tap()
                self?.actions.onOpenRecord(rec.id)
            }, for: .touchUpInside)
            stack.addArrangedSubview(btn)
        }
    }

    private func makeMetricCard(_ m: DashboardMetricPayload) -> UIView {
        let card = UIView()
        card.backgroundColor = MossTheme.card
        card.layer.cornerRadius = 13
        card.layer.cornerCurve = .continuous
        card.layer.borderWidth = 1
        card.layer.borderColor = MossTheme.hairline.cgColor

        let lbl = UILabel()
        lbl.text = m.label
        lbl.font = MossTheme.uiFont(size: 12, weight: .medium)
        lbl.textColor = MossTheme.secondaryInk

        let val = UILabel()
        val.text = m.value
        val.font = MossTheme.uiFont(size: 21, weight: .bold)
        val.textColor = MossTheme.ink
        val.adjustsFontSizeToFitWidth = true
        val.minimumScaleFactor = 0.7

        let sub = UILabel()
        sub.text = m.subtitle
        sub.font = MossTheme.uiFont(size: 11.5)
        sub.textColor = MossTheme.mutedInk

        let s = UIStackView(arrangedSubviews: [lbl, val, sub])
        s.axis = .vertical
        s.spacing = 4
        s.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(s)
        NSLayoutConstraint.activate([
            s.topAnchor.constraint(equalTo: card.topAnchor, constant: 12),
            s.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -12),
            s.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 12),
            s.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -12)
        ])
        return card
    }
}
