import UIKit

/// Home screen: Recents, Favourites, Custom Sections, and Private expandable page tree,
/// with native iOS 26 Liquid Glass section `•••` `# Show` limit popovers.
public final class HomeViewController: UIViewController {
    private let coordinator: MossAppCoordinator
    private let tableView = UITableView(frame: .zero, style: .grouped)
    public var scrollView: UIScrollView { tableView }

    private var snapshot: HomeSnapshot?
    private var expandedPageIds: Set<String> = []
    private var childrenCache: [String: [SidebarNode]] = [:]

    private enum SectionKind: Equatable {
        case recents
        case favorites
        case custom(CustomSectionResolved)
        case privateRoot

        var key: String {
            switch self {
            case .recents: "recents"
            case .favorites: "favorites"
            case .custom(let s): "custom:\(s.id)"
            case .privateRoot: "private"
            }
        }

        var title: String {
            switch self {
            case .recents: "Recents"
            case .favorites: "Favourites"
            case .custom(let s): s.name
            case .privateRoot: "Private"
            }
        }
    }

    private struct FlattenedRow {
        let node: SidebarNode
        let depth: Int
        let showDisclosure: Bool
        let isExpanded: Bool
    }

    private struct SectionModel {
        let kind: SectionKind
        let collapsed: Bool
        let limit: Int?
        let rows: [FlattenedRow]
    }

    private var sections: [SectionModel] = []
    private var lastScrollY: CGFloat = 0

    public init(coordinator: MossAppCoordinator) {
        self.coordinator = coordinator
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.canvas
        additionalSafeAreaInsets.top = 56

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorStyle = .none
        tableView.rowHeight = 44
        tableView.sectionHeaderTopPadding = 6
        tableView.tableHeaderView = UIView(frame: CGRect(x: 0, y: 0, width: 1, height: 0.01))
        tableView.contentInset = UIEdgeInsets(top: 6, left: 0, bottom: 92, right: 0)
        tableView.scrollIndicatorInsets = tableView.contentInset
        tableView.dataSource = self
        tableView.delegate = self
        tableView.register(HomePageCell.self, forCellReuseIdentifier: HomePageCell.reuseId)

        let refresh = UIRefreshControl()
        refresh.tintColor = MossTheme.secondaryInk
        refresh.addAction(UIAction { [weak self] _ in
            self?.reloadData()
            refresh.endRefreshing()
        }, for: .valueChanged)
        tableView.refreshControl = refresh

        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            tableView.topAnchor.constraint(equalTo: view.topAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])

        NotificationCenter.default.addObserver(
            self,
            selector: #selector(handleDataChanged),
            name: .mossDataDidChange,
            object: nil
        )
        reloadData()
    }

    @objc private func handleDataChanged() {
        reloadData()
    }

    public func reloadData() {
        guard let snap = try? coordinator.bridge.homeSnapshot(workspaceId: coordinator.activeWorkspaceId) else {
            return
        }
        snapshot = snap
        // Refresh cached children for currently expanded nodes
        for pid in expandedPageIds {
            if let kids = try? coordinator.bridge.pageChildren(workspaceId: snap.activeWorkspace.id, parentId: pid) {
                childrenCache[pid] = kids
            }
        }
        rebuildSections()
        tableView.reloadData()
    }

    private func rebuildSections() {
        guard let snap = snapshot else {
            sections = []
            updateFooterView()
            return
        }
        let collapsed = Set(snap.collapsedSections)
        let hidden = Set(snap.hiddenSections)
        var built: [SectionModel] = []

        // 1. Recents
        if !snap.recents.isEmpty && !hidden.contains("recents") {
            let isCollapsed = collapsed.contains("recents")
            let rows = isCollapsed ? [] : snap.recents.map {
                FlattenedRow(node: $0, depth: 0, showDisclosure: false, isExpanded: false)
            }
            built.append(SectionModel(kind: .recents, collapsed: isCollapsed, limit: snap.recentsLimit, rows: rows))
        }

        // 2. Favourites
        if !snap.favorites.isEmpty && !hidden.contains("favorites") {
            let isCollapsed = collapsed.contains("favorites")
            let rows = isCollapsed ? [] : snap.favorites.map {
                FlattenedRow(node: $0, depth: 0, showDisclosure: false, isExpanded: false)
            }
            built.append(SectionModel(kind: .favorites, collapsed: isCollapsed, limit: nil, rows: rows))
        }

        // 3. Custom sections
        for cs in snap.customSections {
            let key = "custom:\(cs.id)"
            if hidden.contains(key) { continue }
            let isCollapsed = collapsed.contains(key)
            let rows = isCollapsed ? [] : cs.pages.map {
                FlattenedRow(node: $0, depth: 0, showDisclosure: false, isExpanded: false)
            }
            built.append(SectionModel(kind: .custom(cs), collapsed: isCollapsed, limit: nil, rows: rows))
        }

        // 4. Private (expandable nested tree)
        if !hidden.contains("private") {
            let privateCollapsed = collapsed.contains("private")
            var privateRows: [FlattenedRow] = []
            if !privateCollapsed {
                for node in snap.privatePages {
                    appendTree(node: node, depth: 0, into: &privateRows)
                }
            }
            built.append(SectionModel(kind: .privateRoot, collapsed: privateCollapsed, limit: snap.privateLimit, rows: privateRows))
        }
        sections = built
        updateFooterView()
    }

    private func updateFooterView() {
        guard let snap = snapshot, sections.isEmpty else {
            tableView.tableFooterView = nil
            return
        }

        let footer = UIView(frame: CGRect(x: 0, y: 0, width: max(320, tableView.bounds.width), height: 180))
        let btn = UIButton(type: .system)
        btn.translatesAutoresizingMaskIntoConstraints = false
        var cfg = UIButton.Configuration.plain()
        cfg.image = MossIcons.phosphor("eye", size: 15)
        cfg.imagePadding = 7
        cfg.baseForegroundColor = MossTheme.secondaryInk
        var attr = AttributedString("All sections hidden · Manage sections")
        attr.font = MossTheme.uiFont(size: 14, weight: .medium)
        cfg.attributedTitle = attr
        btn.configuration = cfg
        btn.showsMenuAsPrimaryAction = true
        btn.menu = makeManageSectionsMenu(snapshot: snap)
        footer.addSubview(btn)

        NSLayoutConstraint.activate([
            btn.centerXAnchor.constraint(equalTo: footer.centerXAnchor),
            btn.centerYAnchor.constraint(equalTo: footer.centerYAnchor)
        ])
        tableView.tableFooterView = footer
    }

    private func availableSectionEntries(for snap: HomeSnapshot) -> [(key: String, title: String)] {
        var list: [(String, String)] = []
        if !snap.recents.isEmpty { list.append(("recents", "Recents")) }
        if !snap.favorites.isEmpty { list.append(("favorites", "Favourites")) }
        for cs in snap.customSections {
            list.append(("custom:\(cs.id)", cs.name))
        }
        list.append(("private", "Private"))
        return list
    }

    private func makeManageSectionsMenu(snapshot snap: HomeSnapshot) -> UIMenu {
        let wsId = snap.activeWorkspace.id
        let hiddenSet = Set(snap.hiddenSections)
        let entries = availableSectionEntries(for: snap)
        let toggleActions = entries.map { entry -> UIAction in
            let isVisible = !hiddenSet.contains(entry.key)
            return UIAction(
                title: entry.title,
                image: MossIcons.phosphor(isVisible ? "eye" : "eye-slash", size: 15),
                state: isVisible ? .on : .off
            ) { [weak self] _ in
                MossHaptics.tick()
                try? self?.coordinator.bridge.setSectionHidden(workspaceId: wsId, section: entry.key, hidden: isVisible)
                self?.coordinator.notifyDataChanged()
            }
        }
        return UIMenu(title: "Sidebar sections", children: toggleActions)
    }

    private func appendTree(node: SidebarNode, depth: Int, into rows: inout [FlattenedRow]) {
        let isExpanded = expandedPageIds.contains(node.page.id)
        rows.append(FlattenedRow(
            node: node,
            depth: depth,
            showDisclosure: node.hasChildren,
            isExpanded: isExpanded
        ))
        if isExpanded, let kids = childrenCache[node.page.id] {
            for kid in kids {
                appendTree(node: kid, depth: depth + 1, into: &rows)
            }
        }
    }

    private func toggleExpand(pageId: String) {
        guard let wsId = snapshot?.activeWorkspace.id else { return }
        MossHaptics.tick()
        if expandedPageIds.contains(pageId) {
            expandedPageIds.remove(pageId)
        } else {
            expandedPageIds.insert(pageId)
            if let kids = try? coordinator.bridge.pageChildren(workspaceId: wsId, parentId: pageId) {
                childrenCache[pageId] = kids
            }
        }
        rebuildSections()
        UIView.performWithoutAnimation {
            self.tableView.reloadData()
        }
    }

    private func makeSectionMenu(for section: SectionModel) -> UIMenu? {
        guard let wsId = snapshot?.activeWorkspace.id else { return nil }
        let secKey = section.kind.key
        var items: [UIMenuElement] = []

        if section.kind == .privateRoot || section.kind == .recents {
            let current = section.limit
            let limits: [(String, Int?)] = [
                ("5 items", 5),
                ("10 items", 10),
                ("15 items", 15),
                ("20 items", 20),
                ("All", nil)
            ]
            let showSubmenu = UIMenu(
                title: "Show",
                image: MossIcons.phosphor("hash", size: 16),
                children: limits.map { title, val in
                    UIAction(title: title, state: current == val ? .on : .off) { [weak self] _ in
                        MossHaptics.tick()
                        try? self?.coordinator.bridge.setSectionLimit(workspaceId: wsId, section: secKey, limit: val)
                        self?.reloadData()
                    }
                }
            )
            items.append(showSubmenu)
        }

        if section.kind == .privateRoot {
            items.append(UIMenu(options: .displayInline, children: [
                UIAction(title: "New page", image: MossIcons.phosphor("file-text", size: 16)) { [weak self] _ in
                    self?.coordinator.composeNewPage(kind: .document)
                },
                UIAction(title: "New database", image: MossIcons.phosphor("table", size: 16)) { [weak self] _ in
                    self?.coordinator.composeNewPage(kind: .database)
                }
            ]))
        }

        let hideAction = UIAction(
            title: "Hide section",
            image: MossIcons.phosphor("eye-slash", size: 16)
        ) { [weak self] _ in
            MossHaptics.tick()
            try? self?.coordinator.bridge.setSectionHidden(workspaceId: wsId, section: secKey, hidden: true)
            self?.coordinator.notifyDataChanged()
        }
        items.append(UIMenu(options: .displayInline, children: [hideAction]))

        return UIMenu(title: section.kind.title, children: items)
    }
}

extension HomeViewController: UITableViewDataSource, UITableViewDelegate {
    public func numberOfSections(in tableView: UITableView) -> Int {
        sections.count
    }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        sections[section].rows.count
    }

    public func tableView(_ tableView: UITableView, heightForHeaderInSection section: Int) -> CGFloat {
        34
    }

    public func tableView(_ tableView: UITableView, heightForFooterInSection section: Int) -> CGFloat {
        10
    }

    public func tableView(_ tableView: UITableView, viewForFooterInSection section: Int) -> UIView? {
        UIView()
    }

    public func tableView(_ tableView: UITableView, viewForHeaderInSection section: Int) -> UIView? {
        let model = sections[section]
        let header = HomeSectionHeaderView(
            title: model.kind.title,
            collapsed: model.collapsed,
            menu: makeSectionMenu(for: model)
        )
        header.onToggleCollapse = { [weak self] in
            MossHaptics.tick()
            _ = try? self?.coordinator.bridge.toggleSectionCollapsed(key: model.kind.key)
            self?.reloadData()
        }
        return header
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        guard let cell = tableView.dequeueReusableCell(withIdentifier: HomePageCell.reuseId, for: indexPath) as? HomePageCell else {
            return UITableViewCell()
        }
        let row = sections[indexPath.section].rows[indexPath.row]
        let hasAnyDisclosure = sections[indexPath.section].rows.contains(where: \.showDisclosure)
        cell.configure(
            page: row.node.page,
            depth: row.depth,
            showDisclosure: row.showDisclosure,
            isExpanded: row.isExpanded,
            reserveDisclosureSlot: hasAnyDisclosure
        )
        cell.onToggleDisclosure = { [weak self] in
            self?.toggleExpand(pageId: row.node.page.id)
        }
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let row = sections[indexPath.section].rows[indexPath.row]
        MossHaptics.tap()
        coordinator.openPage(pageId: row.node.page.id)
    }

    public func tableView(
        _ tableView: UITableView,
        contextMenuConfigurationForRowAt indexPath: IndexPath,
        point: CGPoint
    ) -> UIContextMenuConfiguration? {
        let row = sections[indexPath.section].rows[indexPath.row]
        let page = row.node.page
        return UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { [weak self] _ in
            guard let self else { return nil }
            let favTitle = row.node.isFavorite ? "Remove from Favourites" : "Add to Favourites"
            let fav = UIAction(title: favTitle, image: MossIcons.phosphor("star", size: 16)) { _ in
                _ = try? self.coordinator.bridge.toggleFavorite(workspaceId: page.workspaceId, pageId: page.id)
                self.coordinator.notifyDataChanged()
            }
            let subpage = UIAction(title: "Add subpage", image: MossIcons.phosphor("plus", size: 16)) { _ in
                self.coordinator.composeNewPage(parentId: page.id, kind: .document)
            }
            let dup = UIAction(title: "Duplicate", image: MossIcons.phosphor("copy", size: 16)) { _ in
                _ = try? self.coordinator.bridge.duplicatePage(pageId: page.id)
                self.coordinator.notifyDataChanged()
            }
            let trash = UIAction(
                title: "Move to Trash",
                image: MossIcons.phosphor("trash", size: 16),
                attributes: .destructive
            ) { _ in
                try? self.coordinator.bridge.deletePage(pageId: page.id)
                self.coordinator.notifyDataChanged()
            }
            return UIMenu(title: page.displayTitle, children: [fav, subpage, dup, trash])
        }
    }

    public func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let y = scrollView.contentOffset.y
        let delta = y - lastScrollY
        lastScrollY = y
        if y < 20 {
            coordinator.navigationController.setBottomBarHiddenForScroll(false)
        } else if delta > 14 {
            coordinator.navigationController.setBottomBarHiddenForScroll(true)
        } else if delta < -10 {
            coordinator.navigationController.setBottomBarHiddenForScroll(false)
        }
    }
}

private final class HomeSectionHeaderView: UIView {
    var onToggleCollapse: (() -> Void)?

    init(title: String, collapsed: Bool, menu: UIMenu?) {
        super.init(frame: .zero)
        backgroundColor = .clear

        let button = UIButton(type: .system)
        button.translatesAutoresizingMaskIntoConstraints = false
        var cfg = UIButton.Configuration.plain()
        cfg.contentInsets = NSDirectionalEdgeInsets(top: 4, leading: 18, bottom: 4, trailing: 8)
        cfg.baseForegroundColor = MossTheme.secondaryInk
        cfg.image = MossIcons.phosphor(collapsed ? "caret-right" : "caret-down", size: 12)
        cfg.imagePlacement = .trailing
        cfg.imagePadding = 5
        var attr = AttributedString(title)
        attr.font = MossTheme.uiFont(size: 13.5, weight: .medium)
        cfg.attributedTitle = attr
        button.configuration = cfg
        button.addAction(UIAction { [weak self] _ in self?.onToggleCollapse?() }, for: .touchUpInside)
        addSubview(button)

        NSLayoutConstraint.activate([
            button.leadingAnchor.constraint(equalTo: leadingAnchor),
            button.centerYAnchor.constraint(equalTo: centerYAnchor)
        ])

        if let menu {
            let moreButton = UIButton(type: .system)
            moreButton.translatesAutoresizingMaskIntoConstraints = false
            moreButton.setImage(MossIcons.phosphor("dots-three", size: 18), for: .normal)
            moreButton.tintColor = MossTheme.secondaryInk
            moreButton.menu = menu
            moreButton.showsMenuAsPrimaryAction = true
            moreButton.accessibilityLabel = "\(title) options"
            addSubview(moreButton)
            NSLayoutConstraint.activate([
                moreButton.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -16),
                moreButton.centerYAnchor.constraint(equalTo: centerYAnchor),
                moreButton.widthAnchor.constraint(equalToConstant: 36),
                moreButton.heightAnchor.constraint(equalToConstant: 32)
            ])
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

private final class HomePageCell: UITableViewCell {
    static let reuseId = "HomePageCell"

    var onToggleDisclosure: (() -> Void)?

    private let disclosureButton = UIButton(type: .system)
    private let iconLabel = UILabel()
    private let iconImageView = UIImageView()
    private let titleLabel = UILabel()
    private var leadingConstraint: NSLayoutConstraint?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        backgroundColor = .clear
        contentView.backgroundColor = .clear

        let bg = UIView()
        bg.backgroundColor = MossTheme.elevated
        selectedBackgroundView = bg

        disclosureButton.translatesAutoresizingMaskIntoConstraints = false
        disclosureButton.tintColor = MossTheme.secondaryInk
        disclosureButton.addAction(UIAction { [weak self] _ in self?.onToggleDisclosure?() }, for: .touchUpInside)

        iconLabel.translatesAutoresizingMaskIntoConstraints = false
        iconLabel.font = MossTheme.uiFont(size: 18)
        iconLabel.textAlignment = .center

        iconImageView.translatesAutoresizingMaskIntoConstraints = false
        iconImageView.contentMode = .scaleAspectFit
        iconImageView.tintColor = MossTheme.secondaryInk

        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        titleLabel.font = MossTheme.uiFont(size: 16, weight: .regular)
        titleLabel.textColor = MossTheme.ink
        titleLabel.lineBreakMode = .byTruncatingTail

        contentView.addSubview(disclosureButton)
        contentView.addSubview(iconLabel)
        contentView.addSubview(iconImageView)
        contentView.addSubview(titleLabel)

        let leading = disclosureButton.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 12)
        leadingConstraint = leading

        NSLayoutConstraint.activate([
            leading,
            disclosureButton.centerYAnchor.constraint(equalTo: contentView.centerYAnchor),
            disclosureButton.widthAnchor.constraint(equalToConstant: 24),
            disclosureButton.heightAnchor.constraint(equalToConstant: 32),

            iconLabel.leadingAnchor.constraint(equalTo: disclosureButton.trailingAnchor, constant: 2),
            iconLabel.centerYAnchor.constraint(equalTo: contentView.centerYAnchor),
            iconLabel.widthAnchor.constraint(equalToConstant: 24),
            iconLabel.heightAnchor.constraint(equalToConstant: 24),

            iconImageView.centerXAnchor.constraint(equalTo: iconLabel.centerXAnchor),
            iconImageView.centerYAnchor.constraint(equalTo: iconLabel.centerYAnchor),
            iconImageView.widthAnchor.constraint(equalToConstant: 18),
            iconImageView.heightAnchor.constraint(equalToConstant: 18),

            titleLabel.leadingAnchor.constraint(equalTo: iconLabel.trailingAnchor, constant: 10),
            titleLabel.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -18),
            titleLabel.centerYAnchor.constraint(equalTo: contentView.centerYAnchor)
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func configure(page: Page, depth: Int, showDisclosure: Bool, isExpanded: Bool, reserveDisclosureSlot: Bool) {
        let baseLeading: CGFloat = reserveDisclosureSlot ? 10 : -8
        leadingConstraint?.constant = baseLeading + CGFloat(depth) * 18
        disclosureButton.isHidden = !showDisclosure
        if showDisclosure {
            disclosureButton.setImage(
                MossIcons.phosphor(isExpanded ? "caret-down" : "caret-right", size: 13),
                for: .normal
            )
        }

        if !page.icon.isEmpty {
            iconLabel.isHidden = false
            iconImageView.isHidden = true
            iconLabel.text = page.icon
        } else {
            iconLabel.isHidden = true
            iconImageView.isHidden = false
            let name = page.kind == .database ? "table" : "file-text"
            iconImageView.image = MossIcons.phosphor(name, size: 18)
        }

        titleLabel.text = page.displayTitle
    }
}
