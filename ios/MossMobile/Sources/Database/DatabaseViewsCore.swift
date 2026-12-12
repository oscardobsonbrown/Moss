import UIKit

/// Callbacks shared across all 10 database view renderers.
public struct DatabaseViewActions {
    public let onOpenRecord: (String) -> Void
    public let onCreateRecord: ([String: Any]) -> Void
    public let onDeleteRecord: (String) -> Void
    public let onExecuteButton: (String, String) -> Void
    public let onMoveBoardCard: (String, String, String) -> Void
    public let onScrollDelta: (CGFloat, CGFloat) -> Void
}

// MARK: - 1. Table View (Bounded Virtualized + Sticky Right-Edge `OPEN` Pills, `01:30–01:32`)

public final class MossTableViewRenderer: UIView, UITableViewDataSource, UITableViewDelegate {
    private var data: DatabaseViewData
    private var records: [MobileRecordRow]
    private var rowSubtitles: [String] = []
    private var pendingDeletedId: String?
    private let headerBar = UIView()
    private let headerTitleLabel = UILabel()
    private let headerCountLabel = UILabel()
    private let actions: DatabaseViewActions
    private let tableView = UITableView(frame: .zero, style: .plain)
    private var lastScrollY: CGFloat = 0

    public init(data: DatabaseViewData, actions: DatabaseViewActions) {
        self.data = data
        self.records = data.records
        self.actions = actions
        super.init(frame: .zero)
        rebuildSummaries()
        setup()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func rebuildSummaries() {
        let propIds = Array(data.visiblePropertyIds.prefix(2))
        rowSubtitles = records.map { rec in
            propIds.compactMap { pid -> String? in
                let s = rec.cells[pid]?.display ?? ""
                return s.isEmpty ? nil : s
            }.joined(separator: " · ")
        }
    }

    private func setup() {
        backgroundColor = .clear

        // Pinned column header bar above tableView so scrolling rows never trigger section-header snaps
        headerBar.translatesAutoresizingMaskIntoConstraints = false
        headerBar.backgroundColor = MossTheme.surface

        let icon = UIImageView(image: MossIcons.phosphor("text-aa", size: 14))
        icon.tintColor = MossTheme.secondaryInk
        icon.translatesAutoresizingMaskIntoConstraints = false

        headerTitleLabel.text = data.database.properties.first(where: { $0.kind == .title })?.name ?? "Name"
        headerTitleLabel.font = MossTheme.uiFont(size: 13, weight: .medium)
        headerTitleLabel.textColor = MossTheme.secondaryInk
        headerTitleLabel.translatesAutoresizingMaskIntoConstraints = false

        headerCountLabel.text = "\(data.totalCount) items"
        headerCountLabel.font = MossTheme.uiFont(size: 12)
        headerCountLabel.textColor = MossTheme.mutedInk
        headerCountLabel.translatesAutoresizingMaskIntoConstraints = false

        let sep = UIView()
        sep.backgroundColor = MossTheme.hairline
        sep.translatesAutoresizingMaskIntoConstraints = false

        headerBar.addSubview(icon)
        headerBar.addSubview(headerTitleLabel)
        headerBar.addSubview(headerCountLabel)
        headerBar.addSubview(sep)

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.separatorInset = UIEdgeInsets(top: 0, left: 16, bottom: 0, right: 0)
        tableView.sectionHeaderTopPadding = 0
        tableView.rowHeight = 46
        tableView.estimatedRowHeight = 46
        tableView.estimatedSectionHeaderHeight = 0
        tableView.estimatedSectionFooterHeight = 0
        tableView.contentInset = UIEdgeInsets(top: 0, left: 0, bottom: 110, right: 0)
        tableView.verticalScrollIndicatorInsets = UIEdgeInsets(top: 0, left: 0, bottom: 96, right: 0)
        tableView.dataSource = self
        tableView.delegate = self
        tableView.register(TableRowCell.self, forCellReuseIdentifier: TableRowCell.reuseId)
        tableView.register(DatabaseAddRowCell.self, forCellReuseIdentifier: DatabaseAddRowCell.reuseId)

        addSubview(headerBar)
        addSubview(tableView)
        NSLayoutConstraint.activate([
            headerBar.topAnchor.constraint(equalTo: topAnchor),
            headerBar.leadingAnchor.constraint(equalTo: leadingAnchor),
            headerBar.trailingAnchor.constraint(equalTo: trailingAnchor),
            headerBar.heightAnchor.constraint(equalToConstant: 36),

            icon.leadingAnchor.constraint(equalTo: headerBar.leadingAnchor, constant: 16),
            icon.centerYAnchor.constraint(equalTo: headerBar.centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: 14),
            icon.heightAnchor.constraint(equalToConstant: 14),
            headerTitleLabel.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 6),
            headerTitleLabel.centerYAnchor.constraint(equalTo: headerBar.centerYAnchor),
            headerCountLabel.trailingAnchor.constraint(equalTo: headerBar.trailingAnchor, constant: -16),
            headerCountLabel.centerYAnchor.constraint(equalTo: headerBar.centerYAnchor),
            sep.leadingAnchor.constraint(equalTo: headerBar.leadingAnchor),
            sep.trailingAnchor.constraint(equalTo: headerBar.trailingAnchor),
            sep.bottomAnchor.constraint(equalTo: headerBar.bottomAnchor),
            sep.heightAnchor.constraint(equalToConstant: 1.0 / UIScreen.main.scale),

            tableView.topAnchor.constraint(equalTo: headerBar.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: bottomAnchor)
        ])
    }

    public func update(_ newData: DatabaseViewData) {
        self.data = newData
        headerTitleLabel.text = newData.database.properties.first(where: { $0.kind == .title })?.name ?? "Name"
        headerCountLabel.text = "\(newData.totalCount) items"
        if let deletedId = pendingDeletedId,
           !newData.records.contains(where: { $0.id == deletedId }),
           newData.records.map(\.id) == records.map(\.id)
        {
            pendingDeletedId = nil
            records = newData.records
            rebuildSummaries()
            return
        }
        pendingDeletedId = nil
        records = newData.records
        rebuildSummaries()
        tableView.reloadData()
    }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        records.count + 1
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        if indexPath.row == records.count {
            return tableView.dequeueReusableCell(withIdentifier: DatabaseAddRowCell.reuseId, for: indexPath)
        }
        guard let cell = tableView.dequeueReusableCell(withIdentifier: TableRowCell.reuseId, for: indexPath) as? TableRowCell else {
            return UITableViewCell()
        }
        let rec = records[indexPath.row]
        let subtitle = indexPath.row < rowSubtitles.count ? rowSubtitles[indexPath.row] : ""
        cell.configure(record: rec, subtitle: subtitle) { [weak self] in
            MossHaptics.tap()
            self?.actions.onOpenRecord(rec.id)
        }
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        if indexPath.row == records.count {
            actions.onCreateRecord([:])
        } else {
            MossHaptics.tap()
            actions.onOpenRecord(records[indexPath.row].id)
        }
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
            if idx < self.rowSubtitles.count {
                self.rowSubtitles.remove(at: idx)
            }
            self.tableView.deleteRows(at: [IndexPath(row: idx, section: 0)], with: .automatic)
            self.headerCountLabel.text = "\(max(0, self.data.totalCount - 1)) items"
            completion(true)
            self.actions.onDeleteRecord(rec.id)
        }
        deleteAction.image = MossIcons.phosphor("trash", size: 18)
        let config = UISwipeActionsConfiguration(actions: [deleteAction])
        config.performsFirstActionWithFullSwipe = true
        return config
    }

    public func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let y = scrollView.contentOffset.y
        let maxY = max(0, scrollView.contentSize.height + scrollView.adjustedContentInset.bottom - scrollView.bounds.height)
        let delta = y - lastScrollY
        lastScrollY = y
        if y <= 0 {
            actions.onScrollDelta(0, 0)
            return
        }
        guard scrollView.isDragging, y <= maxY else { return }
        actions.onScrollDelta(y, delta)
    }
}

private final class DatabaseAddRowCell: UITableViewCell {
    static let reuseId = "DatabaseAddRowCell"

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .default, reuseIdentifier: reuseIdentifier)
        backgroundColor = .clear
        contentView.backgroundColor = .clear
        textLabel?.text = "+ New page"
        textLabel?.font = MossTheme.uiFont(size: 14.5, weight: .medium)
        textLabel?.textColor = MossTheme.secondaryInk
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

private final class TableRowCell: UITableViewCell {
    static let reuseId = "TableRowCell"
    private var onOpen: (() -> Void)?
    private let iconView = UIImageView()
    private let titleLabel = UILabel()
    private let subLabel = UILabel()
    private let openButton = UIButton(type: .system)

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        backgroundColor = .clear
        contentView.backgroundColor = .clear

        iconView.translatesAutoresizingMaskIntoConstraints = false
        iconView.tintColor = MossTheme.secondaryInk
        iconView.contentMode = .scaleAspectFit

        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        titleLabel.font = MossTheme.uiFont(size: 15, weight: .medium)
        titleLabel.textColor = MossTheme.ink
        titleLabel.lineBreakMode = .byTruncatingTail

        subLabel.translatesAutoresizingMaskIntoConstraints = false
        subLabel.font = MossTheme.uiFont(size: 11.5)
        subLabel.textColor = MossTheme.mutedInk
        subLabel.lineBreakMode = .byTruncatingTail

        let textStack = UIStackView(arrangedSubviews: [titleLabel, subLabel])
        textStack.axis = .vertical
        textStack.spacing = 1
        textStack.translatesAutoresizingMaskIntoConstraints = false

        var cfg = UIButton.Configuration.filled()
        cfg.baseBackgroundColor = MossTheme.card
        cfg.baseForegroundColor = MossTheme.secondaryInk
        cfg.cornerStyle = .fixed
        cfg.background.cornerRadius = 6.5
        cfg.background.strokeColor = MossTheme.hairline
        cfg.background.strokeWidth = 1
        cfg.contentInsets = NSDirectionalEdgeInsets(top: 5, leading: 8, bottom: 5, trailing: 8)
        var attr = AttributedString("OPEN")
        attr.font = MossTheme.uiFont(size: 11, weight: .semibold)
        cfg.attributedTitle = attr
        openButton.configuration = cfg
        openButton.translatesAutoresizingMaskIntoConstraints = false
        openButton.setContentHuggingPriority(.required, for: .horizontal)
        openButton.setContentCompressionResistancePriority(.required, for: .horizontal)
        textStack.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        openButton.addAction(UIAction { [weak self] _ in self?.onOpen?() }, for: .touchUpInside)

        contentView.addSubview(iconView)
        contentView.addSubview(textStack)
        contentView.addSubview(openButton)

        NSLayoutConstraint.activate([
            iconView.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 16),
            iconView.centerYAnchor.constraint(equalTo: contentView.centerYAnchor),
            iconView.widthAnchor.constraint(equalToConstant: 16),
            iconView.heightAnchor.constraint(equalToConstant: 16),

            openButton.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -12),
            openButton.centerYAnchor.constraint(equalTo: contentView.centerYAnchor),
            openButton.widthAnchor.constraint(greaterThanOrEqualToConstant: 50),

            textStack.leadingAnchor.constraint(equalTo: iconView.trailingAnchor, constant: 9),
            textStack.trailingAnchor.constraint(equalTo: openButton.leadingAnchor, constant: -10),
            textStack.centerYAnchor.constraint(equalTo: contentView.centerYAnchor)
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func configure(record: MobileRecordRow, subtitle: String, onOpen: @escaping () -> Void) {
        self.onOpen = onOpen
        // D81: blank page icon for metadata-only records, two-line file-text icon when body has content
        iconView.image = MossIcons.phosphor(record.hasBody ? "file-text" : "file", size: 16)
        titleLabel.text = record.displayTitle
        subLabel.text = subtitle
        let hideSub = subtitle.isEmpty
        if subLabel.isHidden != hideSub {
            subLabel.isHidden = hideSub
        }
    }
}

// MARK: - 2. Gallery View (List & Compact 2-Column Layouts matching `00:40–00:44`)

public final class MossGalleryViewRenderer: UIView, UICollectionViewDataSource, UICollectionViewDelegate {
    private var data: DatabaseViewData
    private let actions: DatabaseViewActions
    private var collectionView: UICollectionView!
    private var lastScrollY: CGFloat = 0

    public init(data: DatabaseViewData, actions: DatabaseViewActions) {
        self.data = data
        self.actions = actions
        super.init(frame: .zero)
        setup()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func setup() {
        backgroundColor = .clear
        collectionView = UICollectionView(frame: .zero, collectionViewLayout: makeLayout())
        collectionView.translatesAutoresizingMaskIntoConstraints = false
        collectionView.backgroundColor = .clear
        collectionView.contentInset = UIEdgeInsets(top: 8, left: 0, bottom: 112, right: 0)
        collectionView.verticalScrollIndicatorInsets = UIEdgeInsets(top: 8, left: 0, bottom: 96, right: 0)
        collectionView.dataSource = self
        collectionView.delegate = self
        collectionView.register(GalleryCardCell.self, forCellWithReuseIdentifier: GalleryCardCell.reuseId)
        addSubview(collectionView)
        NSLayoutConstraint.activate([
            collectionView.topAnchor.constraint(equalTo: topAnchor),
            collectionView.leadingAnchor.constraint(equalTo: leadingAnchor),
            collectionView.trailingAnchor.constraint(equalTo: trailingAnchor),
            collectionView.bottomAnchor.constraint(equalTo: bottomAnchor)
        ])
    }

    private func makeLayout() -> UICollectionViewLayout {
        let isCompact = data.activeView.config["card_layout"]?.stringValue == "compact"
        let columns = isCompact ? 2 : 1
        let itemSize = NSCollectionLayoutSize(
            widthDimension: .fractionalWidth(1.0 / CGFloat(columns)),
            heightDimension: .estimated(isCompact ? 220 : 280)
        )
        let item = NSCollectionLayoutItem(layoutSize: itemSize)
        let groupSize = NSCollectionLayoutSize(
            widthDimension: .fractionalWidth(1.0),
            heightDimension: .estimated(isCompact ? 220 : 280)
        )
        let group = NSCollectionLayoutGroup.horizontal(layoutSize: groupSize, subitem: item, count: columns)
        group.interItemSpacing = .fixed(12)
        let section = NSCollectionLayoutSection(group: group)
        section.interGroupSpacing = 12
        section.contentInsets = NSDirectionalEdgeInsets(top: 6, leading: 14, bottom: 16, trailing: 14)
        return UICollectionViewCompositionalLayout(section: section)
    }

    public func update(_ newData: DatabaseViewData) {
        let oldCompact = data.activeView.config["card_layout"]?.stringValue == "compact"
        let newCompact = newData.activeView.config["card_layout"]?.stringValue == "compact"
        self.data = newData
        if oldCompact != newCompact {
            collectionView.setCollectionViewLayout(makeLayout(), animated: false)
        }
        collectionView.reloadData()
    }

    public func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        data.records.count
    }

    public func collectionView(_ collectionView: UICollectionView, cellForItemAt indexPath: IndexPath) -> UICollectionViewCell {
        guard let cell = collectionView.dequeueReusableCell(withReuseIdentifier: GalleryCardCell.reuseId, for: indexPath) as? GalleryCardCell else {
            return UICollectionViewCell()
        }
        let rec = data.records[indexPath.item]
        let isCompact = data.activeView.config["card_layout"]?.stringValue == "compact"
        cell.configure(
            record: rec,
            visibleIds: data.visiblePropertyIds,
            database: data.database,
            compact: isCompact
        ) { [weak self] propId in
            MossHaptics.tap()
            self?.actions.onExecuteButton(rec.id, propId)
        }
        return cell
    }

    public func collectionView(_ collectionView: UICollectionView, didSelectItemAt indexPath: IndexPath) {
        MossHaptics.tap()
        actions.onOpenRecord(data.records[indexPath.item].id)
    }

    public func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let y = scrollView.contentOffset.y
        let maxY = max(0, scrollView.contentSize.height + scrollView.adjustedContentInset.bottom - scrollView.bounds.height)
        let delta = y - lastScrollY
        lastScrollY = y
        if y <= 0 {
            actions.onScrollDelta(0, 0)
            return
        }
        guard scrollView.isDragging, y <= maxY else { return }
        actions.onScrollDelta(y, delta)
    }
}

private final class GalleryCardCell: UICollectionViewCell {
    static let reuseId = "GalleryCardCell"

    private let previewBanner = UIView()
    private let previewIcon = UIImageView()
    private let previewBadge = UILabel()
    private let titleLabel = UILabel()
    private let propsStack = UIStackView()
    private var previewHeightConstraint: NSLayoutConstraint?

    override init(frame: CGRect) {
        super.init(frame: frame)
        contentView.backgroundColor = MossTheme.card
        contentView.layer.cornerRadius = 14
        contentView.layer.cornerCurve = .continuous
        contentView.layer.borderWidth = 1
        contentView.layer.borderColor = MossTheme.hairline.cgColor
        contentView.clipsToBounds = true

        previewBanner.translatesAutoresizingMaskIntoConstraints = false
        previewBanner.backgroundColor = MossTheme.elevated

        previewIcon.translatesAutoresizingMaskIntoConstraints = false
        previewIcon.contentMode = .scaleAspectFit
        previewIcon.tintColor = MossTheme.secondaryInk

        previewBadge.translatesAutoresizingMaskIntoConstraints = false
        previewBadge.font = MossTheme.uiFont(size: 11, weight: .semibold)
        previewBadge.textColor = MossTheme.mutedInk

        previewBanner.addSubview(previewIcon)
        previewBanner.addSubview(previewBadge)

        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        titleLabel.font = MossTheme.uiFont(size: 16, weight: .semibold)
        titleLabel.textColor = MossTheme.ink
        titleLabel.numberOfLines = 2

        propsStack.axis = .vertical
        propsStack.spacing = 6
        propsStack.alignment = .leading
        propsStack.translatesAutoresizingMaskIntoConstraints = false

        contentView.addSubview(previewBanner)
        contentView.addSubview(titleLabel)
        contentView.addSubview(propsStack)

        let pH = previewBanner.heightAnchor.constraint(equalToConstant: 148)
        previewHeightConstraint = pH

        NSLayoutConstraint.activate([
            previewBanner.topAnchor.constraint(equalTo: contentView.topAnchor),
            previewBanner.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            previewBanner.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            pH,

            previewIcon.centerXAnchor.constraint(equalTo: previewBanner.centerXAnchor),
            previewIcon.centerYAnchor.constraint(equalTo: previewBanner.centerYAnchor, constant: -6),
            previewIcon.widthAnchor.constraint(equalToConstant: 36),
            previewIcon.heightAnchor.constraint(equalToConstant: 36),

            previewBadge.topAnchor.constraint(equalTo: previewIcon.bottomAnchor, constant: 6),
            previewBadge.centerXAnchor.constraint(equalTo: previewBanner.centerXAnchor),

            titleLabel.topAnchor.constraint(equalTo: previewBanner.bottomAnchor, constant: 12),
            titleLabel.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 14),
            titleLabel.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -14),

            propsStack.topAnchor.constraint(equalTo: titleLabel.bottomAnchor, constant: 8),
            propsStack.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 14),
            propsStack.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -14),
            propsStack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -14)
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func configure(
        record: MobileRecordRow,
        visibleIds: [String],
        database: Database,
        compact: Bool,
        onButtonTap: @escaping (String) -> Void
    ) {
        previewHeightConstraint?.constant = compact ? 96 : 148
        titleLabel.font = MossTheme.uiFont(size: compact ? 14.5 : 16, weight: .semibold)
        titleLabel.text = record.displayTitle

        // Distinct crisp card visual header tinted by category/status
        let lower = record.title.lowercased()
        let iconName: String = if lower.contains("watch") { "clock" }
        else if lower.contains("speaker") { "cards" }
        else if lower.contains("book") || lower.contains("wabi") || lower.contains("antifragile") || lower.contains("courage") { "file-text" }
        else if lower.contains("shoe") || lower.contains("ski") { "airplane-tilt" }
        else if lower.contains("coffee") || lower.contains("brew") { "orange-slice" }
        else { "squares-four" }
        previewIcon.image = MossIcons.phosphor(iconName, size: compact ? 26 : 34)
        let catCell = database.properties.first(where: { $0.kind == .select }).flatMap { record.cells[$0.id] }
        let colorKey = catCell?.color ?? "gray"
        previewBanner.backgroundColor = MossTheme.optionBackground(colorKey).withAlphaComponent(0.32)
        previewIcon.tintColor = MossTheme.optionInk(colorKey)
        previewBadge.text = (catCell?.display ?? "").uppercased()
        previewBadge.textColor = MossTheme.optionInk(colorKey).withAlphaComponent(0.8)

        propsStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        for pid in visibleIds {
            guard let cell = record.cells[pid] else { continue }
            if cell.kind == .button {
                var cfg = UIButton.Configuration.filled()
                cfg.baseBackgroundColor = MossTheme.elevated
                cfg.baseForegroundColor = MossTheme.ink
                cfg.cornerStyle = .fixed
                cfg.background.cornerRadius = 8
                cfg.background.strokeColor = MossTheme.hairline
                cfg.background.strokeWidth = 1
                cfg.contentInsets = NSDirectionalEdgeInsets(top: 5, leading: 11, bottom: 5, trailing: 11)
                var attr = AttributedString(cell.display.isEmpty ? cell.propertyName : cell.display)
                attr.font = MossTheme.uiFont(size: 13, weight: .medium)
                cfg.attributedTitle = attr
                let btn = UIButton(configuration: cfg)
                btn.addAction(UIAction { _ in onButtonTap(pid) }, for: .touchUpInside)
                propsStack.addArrangedSubview(btn)
            } else if !cell.display.isEmpty {
                if let color = cell.color, (cell.kind == .select || cell.kind == .status) {
                    propsStack.addArrangedSubview(MossChipBadge(text: cell.display, colorName: color))
                } else {
                    let lbl = UILabel()
                    lbl.text = cell.display
                    lbl.font = MossTheme.uiFont(size: 13.5, weight: cell.kind == .number ? .semibold : .regular)
                    lbl.textColor = cell.kind == .number ? MossTheme.ink : MossTheme.secondaryInk
                    propsStack.addArrangedSubview(lbl)
                }
            }
        }
    }
}

// MARK: - 3. List View

public final class MossListViewRenderer: UIView, UITableViewDataSource, UITableViewDelegate {
    private var data: DatabaseViewData
    private var records: [MobileRecordRow]
    private var rowDetails: [String] = []
    private var pendingDeletedId: String?
    private let actions: DatabaseViewActions
    private let tableView = UITableView(frame: .zero, style: .plain)
    private var lastScrollY: CGFloat = 0

    public init(data: DatabaseViewData, actions: DatabaseViewActions) {
        self.data = data
        self.records = data.records
        self.actions = actions
        super.init(frame: .zero)
        rebuildDetails()
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.sectionHeaderTopPadding = 0
        tableView.rowHeight = 48
        tableView.estimatedRowHeight = 48
        tableView.estimatedSectionHeaderHeight = 0
        tableView.estimatedSectionFooterHeight = 0
        tableView.contentInset = UIEdgeInsets(top: 4, left: 0, bottom: 110, right: 0)
        tableView.verticalScrollIndicatorInsets = UIEdgeInsets(top: 4, left: 0, bottom: 96, right: 0)
        tableView.dataSource = self
        tableView.delegate = self
        tableView.register(ListRowCell.self, forCellReuseIdentifier: ListRowCell.reuseId)
        tableView.register(DatabaseAddRowCell.self, forCellReuseIdentifier: DatabaseAddRowCell.reuseId)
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

    private func rebuildDetails() {
        let propIds = Array(data.visiblePropertyIds.prefix(2))
        rowDetails = records.map { rec in
            propIds.compactMap { pid -> String? in
                let s = rec.cells[pid]?.display ?? ""
                return s.isEmpty ? nil : s
            }.joined(separator: "  ")
        }
    }

    public func update(_ newData: DatabaseViewData) {
        self.data = newData
        if let deletedId = pendingDeletedId,
           !newData.records.contains(where: { $0.id == deletedId }),
           newData.records.map(\.id) == records.map(\.id)
        {
            pendingDeletedId = nil
            records = newData.records
            rebuildDetails()
            return
        }
        pendingDeletedId = nil
        records = newData.records
        rebuildDetails()
        tableView.reloadData()
    }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        records.count + 1
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        if indexPath.row == records.count {
            return tableView.dequeueReusableCell(withIdentifier: DatabaseAddRowCell.reuseId, for: indexPath)
        }
        guard let cell = tableView.dequeueReusableCell(withIdentifier: ListRowCell.reuseId, for: indexPath) as? ListRowCell else {
            return UITableViewCell()
        }
        let rec = records[indexPath.row]
        let trailing = indexPath.row < rowDetails.count ? rowDetails[indexPath.row] : ""
        cell.configure(record: rec, trailing: trailing)
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        if indexPath.row == records.count {
            actions.onCreateRecord([:])
        } else {
            MossHaptics.tap()
            actions.onOpenRecord(records[indexPath.row].id)
        }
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
            if idx < self.rowDetails.count {
                self.rowDetails.remove(at: idx)
            }
            self.tableView.deleteRows(at: [IndexPath(row: idx, section: 0)], with: .automatic)
            completion(true)
            self.actions.onDeleteRecord(rec.id)
        }
        deleteAction.image = MossIcons.phosphor("trash", size: 18)
        let config = UISwipeActionsConfiguration(actions: [deleteAction])
        config.performsFirstActionWithFullSwipe = true
        return config
    }

    public func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let y = scrollView.contentOffset.y
        let maxY = max(0, scrollView.contentSize.height + scrollView.adjustedContentInset.bottom - scrollView.bounds.height)
        let delta = y - lastScrollY
        lastScrollY = y
        if y <= 0 {
            actions.onScrollDelta(0, 0)
            return
        }
        guard scrollView.isDragging, y <= maxY else { return }
        actions.onScrollDelta(y, delta)
    }
}

private final class ListRowCell: UITableViewCell {
    static let reuseId = "ListRowCell"

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: .value1, reuseIdentifier: reuseIdentifier)
        backgroundColor = .clear
        contentView.backgroundColor = .clear
        imageView?.tintColor = MossTheme.secondaryInk
        textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
        textLabel?.textColor = MossTheme.ink
        detailTextLabel?.font = MossTheme.uiFont(size: 13)
        detailTextLabel?.textColor = MossTheme.secondaryInk
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func configure(record: MobileRecordRow, trailing: String) {
        imageView?.image = MossIcons.phosphor(record.hasBody ? "file-text" : "file", size: 17)
        textLabel?.text = record.displayTitle
        detailTextLabel?.text = trailing
    }
}

// MARK: - 4. Board View (Horizontal Columns + Card Movement across Groups)

public final class MossBoardViewRenderer: UIView {
    private var data: DatabaseViewData
    private let actions: DatabaseViewActions
    private let scrollView = UIScrollView()
    private let columnsStack = UIStackView()

    public init(data: DatabaseViewData, actions: DatabaseViewActions) {
        self.data = data
        self.actions = actions
        super.init(frame: .zero)
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        scrollView.showsHorizontalScrollIndicator = false
        scrollView.alwaysBounceHorizontal = true

        columnsStack.axis = .horizontal
        columnsStack.spacing = 12
        columnsStack.alignment = .top
        columnsStack.translatesAutoresizingMaskIntoConstraints = false

        addSubview(scrollView)
        scrollView.addSubview(columnsStack)
        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),

            columnsStack.topAnchor.constraint(equalTo: scrollView.topAnchor, constant: 10),
            columnsStack.bottomAnchor.constraint(equalTo: scrollView.bottomAnchor, constant: -110),
            columnsStack.leadingAnchor.constraint(equalTo: scrollView.leadingAnchor, constant: 14),
            columnsStack.trailingAnchor.constraint(equalTo: scrollView.trailingAnchor, constant: -14)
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
        columnsStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let cols = data.boardColumns ?? []
        let byId = Dictionary(uniqueKeysWithValues: data.records.map { ($0.id, $0) })
        let groupPropId = data.boardGroupPropertyId

        for col in cols {
            let colView = UIView()
            colView.backgroundColor = MossTheme.surface
            colView.layer.cornerRadius = 14
            colView.layer.cornerCurve = .continuous
            colView.layer.borderWidth = 1
            colView.layer.borderColor = MossTheme.hairline.cgColor
            colView.translatesAutoresizingMaskIntoConstraints = false
            colView.widthAnchor.constraint(equalToConstant: 274).isActive = true

            let vStack = UIStackView()
            vStack.axis = .vertical
            vStack.spacing = 8
            vStack.translatesAutoresizingMaskIntoConstraints = false

            // Column Header
            let header = UIStackView()
            header.axis = .horizontal
            header.alignment = .center
            header.spacing = 8
            let badge = MossChipBadge(text: col.title, colorName: col.color)
            let countLbl = UILabel()
            countLbl.text = "\(col.count)"
            countLbl.font = MossTheme.uiFont(size: 13, weight: .medium)
            countLbl.textColor = MossTheme.mutedInk
            header.addArrangedSubview(badge)
            header.addArrangedSubview(countLbl)
            header.addArrangedSubview(UIView())
            vStack.addArrangedSubview(header)

            for rid in col.recordIds {
                guard let rec = byId[rid] else { continue }
                let card = makeBoardCard(record: rec, currentCol: col, allCols: cols, groupPropId: groupPropId)
                vStack.addArrangedSubview(card)
            }

            // Inline + New card in column (D60)
            let addBtn = UIButton(type: .system)
            var cfg = UIButton.Configuration.plain()
            cfg.image = MossIcons.phosphor("plus", size: 15)
            cfg.imagePadding = 6
            cfg.baseForegroundColor = MossTheme.secondaryInk
            var attr = AttributedString("New page")
            attr.font = MossTheme.uiFont(size: 13.5, weight: .medium)
            cfg.attributedTitle = attr
            addBtn.configuration = cfg
            addBtn.contentHorizontalAlignment = .leading
            addBtn.addAction(UIAction { [weak self] _ in
                var defaults: [String: Any] = [:]
                if let gid = groupPropId, !col.key.isEmpty {
                    defaults[gid] = col.key
                }
                self?.actions.onCreateRecord(defaults)
            }, for: .touchUpInside)
            vStack.addArrangedSubview(addBtn)

            colView.addSubview(vStack)
            NSLayoutConstraint.activate([
                vStack.topAnchor.constraint(equalTo: colView.topAnchor, constant: 12),
                vStack.bottomAnchor.constraint(equalTo: colView.bottomAnchor, constant: -10),
                vStack.leadingAnchor.constraint(equalTo: colView.leadingAnchor, constant: 10),
                vStack.trailingAnchor.constraint(equalTo: colView.trailingAnchor, constant: -10)
            ])
            columnsStack.addArrangedSubview(colView)
        }
    }

    private func makeBoardCard(
        record: MobileRecordRow,
        currentCol: BoardColumnPayload,
        allCols: [BoardColumnPayload],
        groupPropId: String?
    ) -> UIView {
        let card = UIView()
        card.backgroundColor = MossTheme.card
        card.layer.cornerRadius = 11
        card.layer.cornerCurve = .continuous
        card.layer.borderWidth = 1
        card.layer.borderColor = MossTheme.hairline.cgColor

        let stack = UIStackView()
        stack.axis = .vertical
        stack.spacing = 6
        stack.alignment = .leading
        stack.translatesAutoresizingMaskIntoConstraints = false

        let topRow = UIStackView()
        topRow.axis = .horizontal
        topRow.alignment = .top
        topRow.spacing = 6
        let titleLbl = UILabel()
        titleLbl.text = record.displayTitle
        titleLbl.font = MossTheme.uiFont(size: 14.5, weight: .semibold)
        titleLbl.textColor = MossTheme.ink
        titleLbl.numberOfLines = 2
        topRow.addArrangedSubview(titleLbl)

        // Quick move-column menu button on card
        if let gid = groupPropId, allCols.count > 1 {
            let moveBtn = UIButton(type: .system)
            moveBtn.setImage(MossIcons.phosphor("dots-three", size: 15), for: .normal)
            moveBtn.tintColor = MossTheme.mutedInk
            moveBtn.showsMenuAsPrimaryAction = true
            moveBtn.menu = UIMenu(title: "Move to group", children: allCols.map { target in
                UIAction(title: target.title, state: target.key == currentCol.key ? .on : .off) { [weak self] _ in
                    MossHaptics.tick()
                    self?.actions.onMoveBoardCard(record.id, gid, target.key)
                }
            })
            moveBtn.widthAnchor.constraint(equalToConstant: 24).isActive = true
            topRow.addArrangedSubview(moveBtn)
        }
        topRow.widthAnchor.constraint(equalToConstant: 230).isActive = true
        stack.addArrangedSubview(topRow)

        for pid in data.visiblePropertyIds.prefix(3) {
            if let cell = record.cells[pid], !cell.display.isEmpty, cell.kind != .button {
                if let c = cell.color, (cell.kind == .select || cell.kind == .status) {
                    stack.addArrangedSubview(MossChipBadge(text: cell.display, colorName: c))
                } else {
                    let lbl = UILabel()
                    lbl.text = cell.display
                    lbl.font = MossTheme.uiFont(size: 12.5)
                    lbl.textColor = MossTheme.secondaryInk
                    stack.addArrangedSubview(lbl)
                }
            }
        }

        card.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: card.topAnchor, constant: 10),
            stack.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -10),
            stack.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 11),
            stack.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -11)
        ])

        let tapBtn = UIButton(type: .custom)
        tapBtn.translatesAutoresizingMaskIntoConstraints = false
        tapBtn.addAction(UIAction { [weak self] _ in
            MossHaptics.tap()
            self?.actions.onOpenRecord(record.id)
        }, for: .touchUpInside)
        card.insertSubview(tapBtn, at: 0)
        NSLayoutConstraint.activate([
            tapBtn.topAnchor.constraint(equalTo: card.topAnchor),
            tapBtn.bottomAnchor.constraint(equalTo: card.bottomAnchor),
            tapBtn.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            tapBtn.trailingAnchor.constraint(equalTo: card.trailingAnchor)
        ])
        return card
    }
}

// MARK: - Shared Colored Chip Badge

public final class MossChipBadge: UIView {
    public init(text: String, colorName: String) {
        super.init(frame: .zero)
        backgroundColor = MossTheme.optionBackground(colorName)
        layer.cornerRadius = 6
        layer.cornerCurve = .continuous

        let dot = UIView()
        dot.backgroundColor = MossTheme.optionDot(colorName)
        dot.layer.cornerRadius = 3
        dot.translatesAutoresizingMaskIntoConstraints = false

        let lbl = UILabel()
        lbl.text = text
        lbl.font = MossTheme.uiFont(size: 12.5, weight: .medium)
        lbl.textColor = MossTheme.optionInk(colorName)
        lbl.translatesAutoresizingMaskIntoConstraints = false

        addSubview(dot)
        addSubview(lbl)
        NSLayoutConstraint.activate([
            dot.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 7),
            dot.centerYAnchor.constraint(equalTo: centerYAnchor),
            dot.widthAnchor.constraint(equalToConstant: 6),
            dot.heightAnchor.constraint(equalToConstant: 6),

            lbl.leadingAnchor.constraint(equalTo: dot.trailingAnchor, constant: 5),
            lbl.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            lbl.topAnchor.constraint(equalTo: topAnchor, constant: 3),
            lbl.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -3)
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}
