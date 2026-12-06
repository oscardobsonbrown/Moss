import UIKit

/// Multi-page View Settings navigation sheet matching `01:00–01:23`:
/// Root `Settings` -> drill-ins for `Layout`, `Property visibility` (with live 6-dot drag-reorder),
/// `Filter`, `Sort`, `Group by`, `Source`, `Edit properties`, and local `Automations`.
public final class DatabaseSettingsSheetController: UINavigationController {
    public init(
        coordinator: MossAppCoordinator,
        viewData: DatabaseViewData,
        onMutated: @escaping () -> Void,
        onOpenSourcePage: @escaping (String) -> Void
    ) {
        let root = DatabaseSettingsRootVC(
            coordinator: coordinator,
            viewData: viewData,
            onMutated: onMutated,
            onOpenSourcePage: onOpenSourcePage
        )
        super.init(rootViewController: root)
        isNavigationBarHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

private final class SettingsSheetHeader: UIView {
    init(title: String, showBack: Bool, onBack: (() -> Void)? = nil) {
        super.init(frame: .zero)
        let titleLbl = UILabel()
        titleLbl.text = title
        titleLbl.font = MossTheme.uiFont(size: 16.5, weight: .semibold)
        titleLbl.textColor = MossTheme.ink
        titleLbl.translatesAutoresizingMaskIntoConstraints = false
        addSubview(titleLbl)

        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 52),
            titleLbl.centerXAnchor.constraint(equalTo: centerXAnchor),
            titleLbl.centerYAnchor.constraint(equalTo: centerYAnchor, constant: 4)
        ])

        if showBack {
            let backBtn = UIButton(type: .system)
            backBtn.translatesAutoresizingMaskIntoConstraints = false
            backBtn.setImage(MossIcons.phosphor("caret-left", size: 20), for: .normal)
            backBtn.tintColor = MossTheme.ink
            backBtn.addAction(UIAction { _ in onBack?() }, for: .touchUpInside)
            addSubview(backBtn)
            NSLayoutConstraint.activate([
                backBtn.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 10),
                backBtn.centerYAnchor.constraint(equalTo: titleLbl.centerYAnchor),
                backBtn.widthAnchor.constraint(equalToConstant: 40),
                backBtn.heightAnchor.constraint(equalToConstant: 40)
            ])
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

// MARK: - Root Settings Screen

private final class DatabaseSettingsRootVC: UIViewController, UITableViewDataSource, UITableViewDelegate {
    private let coordinator: MossAppCoordinator
    private var viewData: DatabaseViewData
    private let onMutated: () -> Void
    private let onOpenSourcePage: (String) -> Void
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)

    init(
        coordinator: MossAppCoordinator,
        viewData: DatabaseViewData,
        onMutated: @escaping () -> Void,
        onOpenSourcePage: @escaping (String) -> Void
    ) {
        self.coordinator = coordinator
        self.viewData = viewData
        self.onMutated = onMutated
        self.onOpenSourcePage = onOpenSourcePage
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg

        let header = SettingsSheetHeader(title: "Settings", showBack: false)
        header.translatesAutoresizingMaskIntoConstraints = false
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self

        view.addSubview(header)
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),

            tableView.topAnchor.constraint(equalTo: header.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        refreshViewData()
    }

    private func refreshViewData() {
        if let fresh = try? coordinator.bridge.databaseViewData(
            databaseId: viewData.database.id,
            viewId: viewData.activeView.id
        ) {
            viewData = fresh
            tableView.reloadData()
        }
    }

    func numberOfSections(in tableView: UITableView) -> Int { 3 }

    func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        section == 2 ? "Data source settings" : nil
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        switch section {
        case 0: 1
        case 1: 5
        default: 3
        }
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .value1, reuseIdentifier: nil)
        cell.backgroundColor = MossTheme.groupedRowBg
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .regular)
        cell.textLabel?.textColor = MossTheme.ink
        cell.detailTextLabel?.font = MossTheme.uiFont(size: 14.5)
        cell.detailTextLabel?.textColor = MossTheme.secondaryInk
        cell.imageView?.tintColor = MossTheme.ink
        cell.accessoryType = .disclosureIndicator

        switch (indexPath.section, indexPath.row) {
        case (0, 0):
            cell.textLabel?.text = viewData.activeView.name
            cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .semibold)
            cell.detailTextLabel?.text = "Rename"
            cell.imageView?.image = MossIcons.phosphor(MossIcons.iconName(for: viewData.activeView.kind), size: 18)
            cell.accessoryType = .none
        case (1, 0):
            cell.textLabel?.text = "Layout"
            cell.detailTextLabel?.text = viewData.activeView.kind.label
            cell.imageView?.image = MossIcons.phosphor("squares-four", size: 18)
        case (1, 1):
            cell.textLabel?.text = "Property visibility"
            cell.detailTextLabel?.text = "\(viewData.visiblePropertyIds.count)"
            cell.imageView?.image = MossIcons.phosphor("eye", size: 18)
        case (1, 2):
            cell.textLabel?.text = "Filter"
            cell.detailTextLabel?.text = viewData.activeView.query.filter == nil ? "None" : "Active"
            cell.imageView?.image = MossIcons.phosphor("funnel-simple", size: 18)
        case (1, 3):
            cell.textLabel?.text = "Sort"
            let count = viewData.activeView.query.sorts.count
            cell.detailTextLabel?.text = count == 0 ? "None" : "\(count)"
            cell.imageView?.image = MossIcons.phosphor("sort-ascending", size: 18)
        case (1, 4):
            cell.textLabel?.text = "Group"
            let groupName = viewData.activeView.query.groupBy
                .flatMap { gid in viewData.database.properties.first(where: { $0.id == gid })?.name } ?? "None"
            cell.detailTextLabel?.text = groupName
            cell.imageView?.image = MossIcons.phosphor("columns", size: 18)
        case (2, 0):
            cell.textLabel?.text = "Source"
            cell.detailTextLabel?.text = viewData.database.name
            cell.imageView?.image = MossIcons.phosphor("arrows-left-right", size: 18)
        case (2, 1):
            cell.textLabel?.text = "Edit properties"
            cell.detailTextLabel?.text = "\(viewData.database.properties.count)"
            cell.imageView?.image = MossIcons.phosphor("sliders-horizontal", size: 18)
        default:
            cell.textLabel?.text = "Automations"
            let count = (try? coordinator.bridge.listAutomations(databaseId: viewData.database.id).count) ?? 0
            cell.detailTextLabel?.text = count > 0 ? "\(count)" : ""
            cell.imageView?.image = MossIcons.phosphor("lightbulb", size: 18)
        }
        return cell
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        MossHaptics.tap()
        switch (indexPath.section, indexPath.row) {
        case (0, 0):
            promptRenameView()
        case (1, 0):
            let vc = LayoutSettingsVC(bridge: coordinator.bridge, viewData: viewData) { [weak self] in
                self?.onMutated()
                self?.refreshViewData()
            }
            navigationController?.pushViewController(vc, animated: true)
        case (1, 1):
            let vc = PropertyVisibilityVC(bridge: coordinator.bridge, viewData: viewData) { [weak self] in
                self?.onMutated()
                self?.refreshViewData()
            }
            navigationController?.pushViewController(vc, animated: true)
        case (1, 2):
            let vc = FilterSettingsVC(bridge: coordinator.bridge, viewData: viewData) { [weak self] in
                self?.onMutated()
                self?.refreshViewData()
            }
            navigationController?.pushViewController(vc, animated: true)
        case (1, 3):
            let vc = SortSettingsVC(bridge: coordinator.bridge, viewData: viewData) { [weak self] in
                self?.onMutated()
                self?.refreshViewData()
            }
            navigationController?.pushViewController(vc, animated: true)
        case (1, 4):
            let vc = GroupBySettingsVC(bridge: coordinator.bridge, viewData: viewData) { [weak self] in
                self?.onMutated()
                self?.refreshViewData()
            }
            navigationController?.pushViewController(vc, animated: true)
        case (2, 0):
            let vc = SourcePickerVC(coordinator: coordinator) { [weak self] pageId in
                self?.dismiss(animated: true) {
                    self?.onOpenSourcePage(pageId)
                }
            }
            navigationController?.pushViewController(vc, animated: true)
        case (2, 1):
            let vc = EditPropertiesVC(bridge: coordinator.bridge, database: viewData.database) { [weak self] in
                self?.onMutated()
                self?.refreshViewData()
            }
            navigationController?.pushViewController(vc, animated: true)
        default:
            let vc = AutomationsSettingsVC(bridge: coordinator.bridge, databaseId: viewData.database.id)
            navigationController?.pushViewController(vc, animated: true)
        }
    }

    private func promptRenameView() {
        let alert = UIAlertController(title: "Rename view", message: nil, preferredStyle: .alert)
        alert.addTextField { $0.text = self.viewData.activeView.name }
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        alert.addAction(UIAlertAction(title: "Save", style: .default) { [weak self] _ in
            guard let self, let text = alert.textFields?.first?.text, !text.trimmingCharacters(in: .whitespaces).isEmpty else { return }
            _ = try? self.coordinator.bridge.updateView(databaseId: self.viewData.database.id, viewId: self.viewData.activeView.id, name: text)
            self.onMutated()
            self.refreshViewData()
        })
        present(alert, animated: true)
    }
}

// MARK: - Property Visibility with Live 6-Dot Drag-to-Reorder (`01:03–01:08`)

private final class PropertyVisibilityVC: UIViewController, UITableViewDataSource, UITableViewDelegate, UITableViewDragDelegate, UITableViewDropDelegate {
    private let bridge: MossBridge
    private let database: Database
    private let viewId: String
    private let onChanged: () -> Void

    private let searchField = UITextField()
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)

    private var shownProps: [Property] = []
    private var hiddenProps: [Property] = []
    private var filterText = ""

    init(bridge: MossBridge, viewData: DatabaseViewData, onChanged: @escaping () -> Void) {
        self.bridge = bridge
        self.database = viewData.database
        self.viewId = viewData.activeView.id
        self.onChanged = onChanged

        let visibleSet = Set(viewData.visiblePropertyIds)
        var shown: [Property] = []
        for id in viewData.visiblePropertyIds {
            if let p = database.properties.first(where: { $0.id == id && $0.kind != .title }) {
                shown.append(p)
            }
        }
        let hidden = database.properties.filter { $0.kind != .title && !visibleSet.contains($0.id) }
        self.shownProps = shown
        self.hiddenProps = hidden
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg

        let header = SettingsSheetHeader(title: "Property visibility", showBack: true) { [weak self] in
            self?.navigationController?.popViewController(animated: true)
        }
        header.translatesAutoresizingMaskIntoConstraints = false

        searchField.translatesAutoresizingMaskIntoConstraints = false
        searchField.backgroundColor = MossTheme.groupedRowBg
        searchField.layer.cornerRadius = 11
        searchField.layer.cornerCurve = .continuous
        searchField.font = MossTheme.uiFont(size: 15)
        searchField.textColor = MossTheme.ink
        searchField.leftView = UIView(frame: CGRect(x: 0, y: 0, width: 12, height: 1))
        searchField.leftViewMode = .always
        searchField.attributedPlaceholder = NSAttributedString(
            string: "Search for a property…",
            attributes: [.foregroundColor: MossTheme.mutedInk]
        )
        searchField.addTarget(self, action: #selector(searchChanged), for: .editingChanged)

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self
        tableView.dragDelegate = self
        tableView.dropDelegate = self
        tableView.dragInteractionEnabled = true

        view.addSubview(header)
        view.addSubview(searchField)
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),

            searchField.topAnchor.constraint(equalTo: header.bottomAnchor, constant: 6),
            searchField.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            searchField.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            searchField.heightAnchor.constraint(equalToConstant: 38),

            tableView.topAnchor.constraint(equalTo: searchField.bottomAnchor, constant: 6),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    @objc private func searchChanged() {
        filterText = searchField.text?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? ""
        tableView.reloadData()
    }

    private func visibleList(for section: Int) -> [Property] {
        let base = section == 0 ? shownProps : hiddenProps
        return filterText.isEmpty ? base : base.filter { $0.name.lowercased().contains(filterText) }
    }

    private func persist() {
        let ids = shownProps.map(\.id)
        _ = try? bridge.updateView(
            databaseId: database.id,
            viewId: viewId,
            configPatch: ["visible_properties": ids]
        )
        onChanged()
    }

    func numberOfSections(in tableView: UITableView) -> Int { 2 }

    func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        section == 0 ? "Shown in view (drag ⋮⋮ to reorder)" : "Hidden in view"
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        visibleList(for: section).count
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
        let prop = visibleList(for: indexPath.section)[indexPath.row]
        cell.backgroundColor = MossTheme.groupedRowBg
        cell.selectionStyle = .none

        let handle = UIImageView(image: MossIcons.phosphor("dots-six-vertical", size: 16))
        handle.tintColor = MossTheme.mutedInk
        handle.translatesAutoresizingMaskIntoConstraints = false

        let icon = UIImageView(image: MossIcons.phosphor(MossIcons.iconName(for: prop.kind), size: 17))
        icon.tintColor = MossTheme.ink
        icon.translatesAutoresizingMaskIntoConstraints = false

        let lbl = UILabel()
        lbl.text = prop.name
        lbl.font = MossTheme.uiFont(size: 15.5)
        lbl.textColor = MossTheme.ink
        lbl.translatesAutoresizingMaskIntoConstraints = false

        let eyeBtn = UIButton(type: .system)
        eyeBtn.translatesAutoresizingMaskIntoConstraints = false
        eyeBtn.setImage(MossIcons.phosphor(indexPath.section == 0 ? "eye" : "eye-slash", size: 18), for: .normal)
        eyeBtn.tintColor = indexPath.section == 0 ? MossTheme.ink : MossTheme.mutedInk
        eyeBtn.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            MossHaptics.tick()
            if indexPath.section == 0 {
                if let idx = self.shownProps.firstIndex(where: { $0.id == prop.id }) {
                    let removed = self.shownProps.remove(at: idx)
                    self.hiddenProps.insert(removed, at: 0)
                }
            } else {
                if let idx = self.hiddenProps.firstIndex(where: { $0.id == prop.id }) {
                    let removed = self.hiddenProps.remove(at: idx)
                    self.shownProps.append(removed)
                }
            }
            self.persist()
            self.tableView.reloadData()
        }, for: .touchUpInside)

        cell.contentView.addSubview(handle)
        cell.contentView.addSubview(icon)
        cell.contentView.addSubview(lbl)
        cell.contentView.addSubview(eyeBtn)

        NSLayoutConstraint.activate([
            handle.leadingAnchor.constraint(equalTo: cell.contentView.leadingAnchor, constant: 12),
            handle.centerYAnchor.constraint(equalTo: cell.contentView.centerYAnchor),
            handle.widthAnchor.constraint(equalToConstant: 16),
            handle.heightAnchor.constraint(equalToConstant: 16),

            icon.leadingAnchor.constraint(equalTo: handle.trailingAnchor, constant: 8),
            icon.centerYAnchor.constraint(equalTo: cell.contentView.centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: 18),
            icon.heightAnchor.constraint(equalToConstant: 18),

            lbl.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 10),
            lbl.centerYAnchor.constraint(equalTo: cell.contentView.centerYAnchor),
            lbl.trailingAnchor.constraint(lessThanOrEqualTo: eyeBtn.leadingAnchor, constant: -8),

            eyeBtn.trailingAnchor.constraint(equalTo: cell.contentView.trailingAnchor, constant: -14),
            eyeBtn.centerYAnchor.constraint(equalTo: cell.contentView.centerYAnchor),
            eyeBtn.widthAnchor.constraint(equalToConstant: 32),
            eyeBtn.heightAnchor.constraint(equalToConstant: 32)
        ])
        return cell
    }

    func tableView(_ tableView: UITableView, itemsForBeginning session: UIDragSession, at indexPath: IndexPath) -> [UIDragItem] {
        guard indexPath.section == 0, filterText.isEmpty else { return [] }
        MossHaptics.lift()
        let prop = shownProps[indexPath.row]
        let item = UIDragItem(itemProvider: NSItemProvider(object: prop.id as NSString))
        item.localObject = prop
        return [item]
    }

    func tableView(_ tableView: UITableView, dropSessionDidUpdate session: UIDropSession, withDestinationIndexPath destinationIndexPath: IndexPath?) -> UITableViewDropProposal {
        guard destinationIndexPath?.section == 0 else {
            return UITableViewDropProposal(operation: .forbidden)
        }
        return UITableViewDropProposal(operation: .move, intent: .insertAtDestinationIndexPath)
    }

    func tableView(_ tableView: UITableView, performDropWith coordinator: UITableViewDropCoordinator) {
        guard let item = coordinator.items.first,
              let src = item.sourceIndexPath,
              let dst = coordinator.destinationIndexPath,
              src.section == 0, dst.section == 0 else { return }
        let moved = shownProps.remove(at: src.row)
        shownProps.insert(moved, at: min(dst.row, shownProps.count))
        tableView.moveRow(at: src, to: dst)
        MossHaptics.tick()
        persist()
    }
}

// MARK: - Layout Settings Screen (`01:12–01:13`: 10-View Grid + Card Layout Compact/List)

private final class LayoutSettingsVC: UIViewController {
    private let bridge: MossBridge
    private var viewData: DatabaseViewData
    private let onChanged: () -> Void
    private let scrollView = UIScrollView()
    private let stack = UIStackView()

    init(bridge: MossBridge, viewData: DatabaseViewData, onChanged: @escaping () -> Void) {
        self.bridge = bridge
        self.viewData = viewData
        self.onChanged = onChanged
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg

        let header = SettingsSheetHeader(title: "Layout", showBack: true) { [weak self] in
            self?.navigationController?.popViewController(animated: true)
        }
        header.translatesAutoresizingMaskIntoConstraints = false
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        stack.axis = .vertical
        stack.spacing = 16
        stack.translatesAutoresizingMaskIntoConstraints = false

        view.addSubview(header)
        view.addSubview(scrollView)
        scrollView.addSubview(stack)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),

            scrollView.topAnchor.constraint(equalTo: header.bottomAnchor, constant: 4),
            scrollView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            stack.topAnchor.constraint(equalTo: scrollView.topAnchor, constant: 8),
            stack.leadingAnchor.constraint(equalTo: scrollView.leadingAnchor, constant: 16),
            stack.trailingAnchor.constraint(equalTo: scrollView.trailingAnchor, constant: -16),
            stack.bottomAnchor.constraint(equalTo: scrollView.bottomAnchor, constant: -28),
            stack.widthAnchor.constraint(equalTo: scrollView.widthAnchor, constant: -32)
        ])

        rebuildContent()
    }

    private func rebuildContent() {
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }

        // 3-column grid of all 10 ViewKinds
        let kinds = ViewKind.allCases
        var rowIndex = 0
        while rowIndex < kinds.count {
            let row = UIStackView()
            row.axis = .horizontal
            row.spacing = 8
            row.distribution = .fillEqually
            for col in 0..<3 {
                let idx = rowIndex + col
                if idx < kinds.count {
                    let kind = kinds[idx]
                    let selected = kind == viewData.activeView.kind
                    row.addArrangedSubview(makeLayoutTile(kind: kind, selected: selected))
                } else {
                    row.addArrangedSubview(UIView())
                }
            }
            stack.addArrangedSubview(row)
            rowIndex += 3
        }

        // Display toggles
        let cfg = viewData.activeView.config
        let showIcon = cfg["show_page_icon"]?.boolValue ?? false
        let wrapAll = cfg["wrap_all_content"]?.boolValue ?? false
        let fitMedia = cfg["fit_media"]?.boolValue ?? true

        stack.addArrangedSubview(makeToggleCard([
            ("Show page icon", showIcon, { [weak self] on in self?.patchConfig(["show_page_icon": on]) }),
            ("Wrap all content", wrapAll, { [weak self] on in self?.patchConfig(["wrap_all_content": on]) }),
            ("Fit media", fitMedia, { [weak self] on in self?.patchConfig(["fit_media": on]) })
        ]))

        // Card layout selector (Compact vs List — matching `01:12`!)
        let cardLayout = cfg["card_layout"]?.stringValue ?? "list"
        let cardHeader = UILabel()
        cardHeader.text = "Card layout"
        cardHeader.font = MossTheme.uiFont(size: 13.5, weight: .medium)
        cardHeader.textColor = MossTheme.secondaryInk
        stack.addArrangedSubview(cardHeader)

        let cardRow = UIStackView()
        cardRow.axis = .horizontal
        cardRow.spacing = 10
        cardRow.distribution = .fillEqually
        cardRow.addArrangedSubview(makeCardLayoutOption(title: "Compact", selected: cardLayout == "compact") { [weak self] in
            self?.patchConfig(["card_layout": "compact"])
        })
        cardRow.addArrangedSubview(makeCardLayoutOption(title: "List", selected: cardLayout != "compact") { [weak self] in
            self?.patchConfig(["card_layout": "list"])
        })
        stack.addArrangedSubview(cardRow)
    }

    private func makeLayoutTile(kind: ViewKind, selected: Bool) -> UIButton {
        var cfg = UIButton.Configuration.filled()
        cfg.baseBackgroundColor = selected ? MossTheme.accent.withAlphaComponent(0.18) : MossTheme.groupedRowBg
        cfg.baseForegroundColor = selected ? MossTheme.accent : MossTheme.ink
        cfg.image = MossIcons.phosphor(MossIcons.iconName(for: kind), size: 20)
        cfg.imagePlacement = .top
        cfg.imagePadding = 6
        cfg.cornerStyle = .medium
        var attr = AttributedString(kind.label)
        attr.font = MossTheme.uiFont(size: 12.5, weight: .medium)
        cfg.attributedTitle = attr
        let btn = UIButton(configuration: cfg)
        btn.heightAnchor.constraint(equalToConstant: 68).isActive = true
        btn.layer.cornerRadius = 12
        btn.layer.borderWidth = selected ? 1.5 : 1
        btn.layer.borderColor = selected ? MossTheme.accent.cgColor : MossTheme.hairline.cgColor
        btn.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            MossHaptics.tick()
            _ = try? self.bridge.updateView(databaseId: self.viewData.database.id, viewId: self.viewData.activeView.id, kind: kind)
            self.reloadLocal()
        }, for: .touchUpInside)
        return btn
    }

    private func makeCardLayoutOption(title: String, selected: Bool, onTap: @escaping () -> Void) -> UIButton {
        var cfg = UIButton.Configuration.filled()
        cfg.baseBackgroundColor = selected ? MossTheme.accent.withAlphaComponent(0.18) : MossTheme.groupedRowBg
        cfg.baseForegroundColor = selected ? MossTheme.accent : MossTheme.ink
        cfg.cornerStyle = .medium
        var attr = AttributedString(title)
        attr.font = MossTheme.uiFont(size: 14, weight: .semibold)
        cfg.attributedTitle = attr
        let btn = UIButton(configuration: cfg)
        btn.heightAnchor.constraint(equalToConstant: 64).isActive = true
        btn.layer.cornerRadius = 12
        btn.layer.borderWidth = selected ? 1.5 : 1
        btn.layer.borderColor = selected ? MossTheme.accent.cgColor : MossTheme.hairline.cgColor
        btn.addAction(UIAction { _ in
            MossHaptics.tick()
            onTap()
        }, for: .touchUpInside)
        return btn
    }

    private func makeToggleCard(_ items: [(String, Bool, (Bool) -> Void)]) -> UIView {
        let box = UIView()
        box.backgroundColor = MossTheme.groupedRowBg
        box.layer.cornerRadius = 14
        box.layer.cornerCurve = .continuous
        let vStack = UIStackView()
        vStack.axis = .vertical
        vStack.translatesAutoresizingMaskIntoConstraints = false
        for (i, item) in items.enumerated() {
            let row = UIView()
            let lbl = UILabel()
            lbl.text = item.0
            lbl.font = MossTheme.uiFont(size: 15.5)
            lbl.textColor = MossTheme.ink
            lbl.translatesAutoresizingMaskIntoConstraints = false
            let sw = UISwitch()
            sw.isOn = item.1
            sw.onTintColor = MossTheme.accent
            sw.translatesAutoresizingMaskIntoConstraints = false
            sw.addAction(UIAction { _ in item.2(sw.isOn) }, for: .valueChanged)
            row.addSubview(lbl)
            row.addSubview(sw)
            NSLayoutConstraint.activate([
                row.heightAnchor.constraint(equalToConstant: 48),
                lbl.leadingAnchor.constraint(equalTo: row.leadingAnchor, constant: 16),
                lbl.centerYAnchor.constraint(equalTo: row.centerYAnchor),
                sw.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
                sw.centerYAnchor.constraint(equalTo: row.centerYAnchor)
            ])
            vStack.addArrangedSubview(row)
            if i < items.count - 1 {
                let sep = UIView()
                sep.backgroundColor = MossTheme.hairline
                sep.heightAnchor.constraint(equalToConstant: 1.0 / UIScreen.main.scale).isActive = true
                vStack.addArrangedSubview(sep)
            }
        }
        box.addSubview(vStack)
        NSLayoutConstraint.activate([
            vStack.topAnchor.constraint(equalTo: box.topAnchor),
            vStack.bottomAnchor.constraint(equalTo: box.bottomAnchor),
            vStack.leadingAnchor.constraint(equalTo: box.leadingAnchor),
            vStack.trailingAnchor.constraint(equalTo: box.trailingAnchor)
        ])
        return box
    }

    private func patchConfig(_ patch: [String: Any]) {
        _ = try? bridge.updateView(databaseId: viewData.database.id, viewId: viewData.activeView.id, configPatch: patch)
        reloadLocal()
    }

    private func reloadLocal() {
        if let fresh = try? bridge.databaseViewData(databaseId: viewData.database.id, viewId: viewData.activeView.id) {
            viewData = fresh
            rebuildContent()
        }
        onChanged()
    }
}

// MARK: - Group By, Sort, Filter, Source, Edit Properties & Automations

private final class GroupBySettingsVC: UIViewController, UITableViewDataSource, UITableViewDelegate {
    private let bridge: MossBridge
    private let viewData: DatabaseViewData
    private let onChanged: () -> Void
    private var selectedId: String?
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)

    init(bridge: MossBridge, viewData: DatabaseViewData, onChanged: @escaping () -> Void) {
        self.bridge = bridge
        self.viewData = viewData
        self.onChanged = onChanged
        self.selectedId = viewData.activeView.query.groupBy
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        let header = SettingsSheetHeader(title: "Group by", showBack: true) { [weak self] in
            self?.navigationController?.popViewController(animated: true)
        }
        header.translatesAutoresizingMaskIntoConstraints = false
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self
        view.addSubview(header)
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.topAnchor.constraint(equalTo: header.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        viewData.database.properties.count + 1
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
        cell.backgroundColor = MossTheme.groupedRowBg
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5)
        cell.textLabel?.textColor = MossTheme.ink
        if indexPath.row == 0 {
            cell.textLabel?.text = "None"
            cell.accessoryType = selectedId == nil ? .checkmark : .none
        } else {
            let p = viewData.database.properties[indexPath.row - 1]
            cell.textLabel?.text = p.name
            cell.imageView?.image = MossIcons.phosphor(MossIcons.iconName(for: p.kind), size: 17)
            cell.imageView?.tintColor = MossTheme.ink
            cell.accessoryType = selectedId == p.id ? .checkmark : .none
        }
        cell.tintColor = MossTheme.accent
        return cell
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        MossHaptics.tick()
        if indexPath.row == 0 {
            selectedId = nil
            _ = try? bridge.updateView(databaseId: viewData.database.id, viewId: viewData.activeView.id, clearGroupBy: true)
        } else {
            let p = viewData.database.properties[indexPath.row - 1]
            selectedId = p.id
            _ = try? bridge.updateView(databaseId: viewData.database.id, viewId: viewData.activeView.id, groupBy: p.id)
        }
        onChanged()
        tableView.reloadData()
    }
}

private final class SortSettingsVC: UIViewController, UITableViewDataSource, UITableViewDelegate {
    private let bridge: MossBridge
    private var viewData: DatabaseViewData
    private let onChanged: () -> Void
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)

    init(bridge: MossBridge, viewData: DatabaseViewData, onChanged: @escaping () -> Void) {
        self.bridge = bridge
        self.viewData = viewData
        self.onChanged = onChanged
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        let header = SettingsSheetHeader(title: "Sort", showBack: true) { [weak self] in
            self?.navigationController?.popViewController(animated: true)
        }
        header.translatesAutoresizingMaskIntoConstraints = false
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self
        view.addSubview(header)
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.topAnchor.constraint(equalTo: header.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        viewData.database.properties.count + 1
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .value1, reuseIdentifier: nil)
        cell.backgroundColor = MossTheme.groupedRowBg
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5)
        cell.textLabel?.textColor = MossTheme.ink
        cell.detailTextLabel?.font = MossTheme.uiFont(size: 13.5)
        cell.detailTextLabel?.textColor = MossTheme.accent
        if indexPath.row == 0 {
            cell.textLabel?.text = "Clear sorts"
            cell.textLabel?.textColor = MossTheme.destructive
        } else {
            let p = viewData.database.properties[indexPath.row - 1]
            cell.textLabel?.text = p.name
            cell.imageView?.image = MossIcons.phosphor(MossIcons.iconName(for: p.kind), size: 17)
            cell.imageView?.tintColor = MossTheme.ink
            if let existing = viewData.activeView.query.sorts.first(where: { $0.propertyId == p.id }) {
                cell.detailTextLabel?.text = existing.descending ? "Descending ↓" : "Ascending ↑"
            }
        }
        return cell
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        MossHaptics.tick()
        var query = viewData.activeView.query
        if indexPath.row == 0 {
            query.sorts = []
        } else {
            let p = viewData.database.properties[indexPath.row - 1]
            if let existing = query.sorts.first(where: { $0.propertyId == p.id }) {
                query.sorts = [SortRule(propertyId: p.id, descending: !existing.descending)]
            } else {
                query.sorts = [SortRule(propertyId: p.id, descending: false)]
            }
        }
        _ = try? bridge.updateView(databaseId: viewData.database.id, viewId: viewData.activeView.id, query: query)
        if let fresh = try? bridge.databaseViewData(databaseId: viewData.database.id, viewId: viewData.activeView.id) {
            viewData = fresh
        }
        onChanged()
        tableView.reloadData()
    }
}

private final class FilterSettingsVC: UIViewController, UITableViewDataSource, UITableViewDelegate {
    private let bridge: MossBridge
    private var viewData: DatabaseViewData
    private let onChanged: () -> Void
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)

    init(bridge: MossBridge, viewData: DatabaseViewData, onChanged: @escaping () -> Void) {
        self.bridge = bridge
        self.viewData = viewData
        self.onChanged = onChanged
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        let header = SettingsSheetHeader(title: "Filter", showBack: true) { [weak self] in
            self?.navigationController?.popViewController(animated: true)
        }
        header.translatesAutoresizingMaskIntoConstraints = false
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self
        view.addSubview(header)
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.topAnchor.constraint(equalTo: header.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    private var filterableProps: [Property] {
        viewData.database.properties.filter { !$0.options.isEmpty || $0.kind == .checkbox }
    }

    func numberOfSections(in tableView: UITableView) -> Int { filterableProps.count + 1 }

    func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        section == 0 ? nil : filterableProps[section - 1].name
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        if section == 0 { return 1 }
        let p = filterableProps[section - 1]
        return p.kind == .checkbox ? 2 : p.options.count
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
        cell.backgroundColor = MossTheme.groupedRowBg
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5)
        if indexPath.section == 0 {
            cell.textLabel?.text = "Clear all filters"
            cell.textLabel?.textColor = MossTheme.destructive
        } else {
            let p = filterableProps[indexPath.section - 1]
            cell.textLabel?.textColor = MossTheme.ink
            cell.textLabel?.text = p.kind == .checkbox
                ? (indexPath.row == 0 ? "Is checked" : "Is unchecked")
                : p.options[indexPath.row].name
        }
        return cell
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        MossHaptics.tick()
        var query = viewData.activeView.query
        if indexPath.section == 0 {
            query.filter = nil
        } else {
            let p = filterableProps[indexPath.section - 1]
            let val: JSONValue = p.kind == .checkbox
                ? .bool(indexPath.row == 0)
                : .string(p.options[indexPath.row].name)
            query.filter = .object([
                "type": .string("rule"),
                "value": .object([
                    "property_id": .string(p.id),
                    "op": .string("eq"),
                    "value": val
                ])
            ])
        }
        _ = try? bridge.updateView(databaseId: viewData.database.id, viewId: viewData.activeView.id, query: query)
        onChanged()
        navigationController?.popViewController(animated: true)
    }
}

private final class SourcePickerVC: UIViewController, UITableViewDataSource, UITableViewDelegate {
    private let coordinator: MossAppCoordinator
    private let onPick: (String) -> Void
    private var sources: [DatabaseSummary] = []
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)

    init(coordinator: MossAppCoordinator, onPick: @escaping (String) -> Void) {
        self.coordinator = coordinator
        self.onPick = onPick
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        sources = (try? coordinator.bridge.listDatabases(workspaceId: coordinator.activeWorkspaceId)) ?? []
        let header = SettingsSheetHeader(title: "Source", showBack: true) { [weak self] in
            self?.navigationController?.popViewController(animated: true)
        }
        header.translatesAutoresizingMaskIntoConstraints = false
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self
        view.addSubview(header)
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.topAnchor.constraint(equalTo: header.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        "Existing data sources"
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { sources.count }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        let s = sources[indexPath.row]
        cell.backgroundColor = MossTheme.groupedRowBg
        cell.textLabel?.text = "\(s.icon) \(s.name)"
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
        cell.textLabel?.textColor = MossTheme.ink
        cell.detailTextLabel?.text = "\(s.viewCount) views · \(s.propertyCount) properties"
        cell.detailTextLabel?.font = MossTheme.uiFont(size: 12.5)
        cell.detailTextLabel?.textColor = MossTheme.secondaryInk
        return cell
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        onPick(sources[indexPath.row].pageId)
    }
}

private final class EditPropertiesVC: UIViewController, UITableViewDataSource, UITableViewDelegate {
    private let bridge: MossBridge
    private var database: Database
    private let onChanged: () -> Void
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)

    init(bridge: MossBridge, database: Database, onChanged: @escaping () -> Void) {
        self.bridge = bridge
        self.database = database
        self.onChanged = onChanged
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        let header = SettingsSheetHeader(title: "Properties", showBack: true) { [weak self] in
            self?.navigationController?.popViewController(animated: true)
        }
        header.translatesAutoresizingMaskIntoConstraints = false
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self

        let addBtn = UIButton(type: .system)
        addBtn.translatesAutoresizingMaskIntoConstraints = false
        var cfg = UIButton.Configuration.filled()
        cfg.baseBackgroundColor = MossTheme.groupedRowBg
        cfg.baseForegroundColor = MossTheme.ink
        cfg.image = MossIcons.phosphor("plus", size: 17)
        cfg.imagePadding = 10
        cfg.cornerStyle = .large
        var attr = AttributedString("New property")
        attr.font = MossTheme.uiFont(size: 15.5, weight: .medium)
        cfg.attributedTitle = attr
        addBtn.configuration = cfg
        addBtn.contentHorizontalAlignment = .leading
        addBtn.addAction(UIAction { [weak self] _ in self?.promptAddProperty() }, for: .touchUpInside)

        view.addSubview(header)
        view.addSubview(tableView)
        view.addSubview(addBtn)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),

            addBtn.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            addBtn.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            addBtn.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -10),
            addBtn.heightAnchor.constraint(equalToConstant: 46),

            tableView.topAnchor.constraint(equalTo: header.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: addBtn.topAnchor, constant: -8)
        ])
    }

    private func promptAddProperty() {
        let kinds: [PropertyKind] = [.text, .number, .select, .multiSelect, .status, .date, .person, .checkbox, .url, .email, .phone, .place]
        let picker = UIAlertController(title: "New property type", message: nil, preferredStyle: .actionSheet)
        for k in kinds {
            picker.addAction(UIAlertAction(title: k.label, style: .default) { [weak self] _ in
                self?.promptNameAndAdd(kind: k)
            })
        }
        picker.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        present(picker, animated: true)
    }

    private func promptNameAndAdd(kind: PropertyKind) {
        let alert = UIAlertController(title: "Add \(kind.label)", message: nil, preferredStyle: .alert)
        alert.addTextField { $0.placeholder = kind.label; $0.autocapitalizationType = .words }
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        alert.addAction(UIAlertAction(title: "Add", style: .default) { [weak self] _ in
            guard let self else { return }
            let raw = alert.textFields?.first?.text?.trimmingCharacters(in: .whitespaces) ?? ""
            let name = raw.isEmpty ? kind.label : raw
            if let updated = try? self.bridge.addProperty(databaseId: self.database.id, name: name, kind: kind) {
                self.database = updated
                self.tableView.reloadData()
                self.onChanged()
            }
        })
        present(alert, animated: true)
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        database.properties.count
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .value1, reuseIdentifier: nil)
        let prop = database.properties[indexPath.row]
        cell.backgroundColor = MossTheme.groupedRowBg
        cell.textLabel?.text = prop.name
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5)
        cell.textLabel?.textColor = MossTheme.ink
        cell.detailTextLabel?.text = prop.kind.label
        cell.detailTextLabel?.font = MossTheme.uiFont(size: 13.5)
        cell.detailTextLabel?.textColor = MossTheme.secondaryInk
        cell.imageView?.image = MossIcons.phosphor(MossIcons.iconName(for: prop.kind), size: 17)
        cell.imageView?.tintColor = MossTheme.ink
        return cell
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let prop = database.properties[indexPath.row]
        let alert = UIAlertController(title: "Rename property", message: nil, preferredStyle: .alert)
        alert.addTextField { $0.text = prop.name }
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        alert.addAction(UIAlertAction(title: "Save", style: .default) { [weak self] _ in
            guard let self, let name = alert.textFields?.first?.text, !name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
            if let updated = try? self.bridge.renameProperty(databaseId: self.database.id, propertyId: prop.id, name: name) {
                self.database = updated
                self.tableView.reloadData()
                self.onChanged()
            }
        })
        present(alert, animated: true)
    }

    func tableView(_ tableView: UITableView, trailingSwipeActionsConfigurationForRowAt indexPath: IndexPath) -> UISwipeActionsConfiguration? {
        let prop = database.properties[indexPath.row]
        guard prop.kind != .title else { return nil }
        let del = UIContextualAction(style: .destructive, title: "Delete") { [weak self] _, _, done in
            guard let self else { done(false); return }
            if let updated = try? self.bridge.deleteProperty(databaseId: self.database.id, propertyId: prop.id) {
                self.database = updated
                self.tableView.reloadData()
                self.onChanged()
            }
            done(true)
        }
        return UISwipeActionsConfiguration(actions: [del])
    }
}

private final class AutomationsSettingsVC: UIViewController, UITableViewDataSource {
    private let bridge: MossBridge
    private let databaseId: String
    private var automations: [LocalAutomation] = []
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)

    init(bridge: MossBridge, databaseId: String) {
        self.bridge = bridge
        self.databaseId = databaseId
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        automations = (try? bridge.listAutomations(databaseId: databaseId)) ?? []
        let header = SettingsSheetHeader(title: "Local Automations", showBack: true) { [weak self] in
            self?.navigationController?.popViewController(animated: true)
        }
        header.translatesAutoresizingMaskIntoConstraints = false
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.dataSource = self
        view.addSubview(header)
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.topAnchor.constraint(equalTo: header.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        max(1, automations.count)
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        cell.backgroundColor = MossTheme.groupedRowBg
        cell.selectionStyle = .none
        if automations.isEmpty {
            cell.textLabel?.text = "No local automations configured"
            cell.textLabel?.font = MossTheme.uiFont(size: 14.5)
            cell.textLabel?.textColor = MossTheme.secondaryInk
            return cell
        }
        let item = automations[indexPath.row]
        cell.textLabel?.text = item.name
        cell.textLabel?.font = MossTheme.uiFont(size: 15, weight: .medium)
        cell.textLabel?.textColor = MossTheme.ink
        cell.detailTextLabel?.text = "\(item.trigger) → \(item.action)"
        cell.detailTextLabel?.font = MossTheme.uiFont(size: 12.5)
        cell.detailTextLabel?.textColor = MossTheme.secondaryInk
        let sw = UISwitch()
        sw.isOn = item.enabled
        sw.onTintColor = MossTheme.accent
        sw.addAction(UIAction { [weak self] _ in
            try? self?.bridge.toggleAutomation(id: item.id)
        }, for: .valueChanged)
        cell.accessoryView = sw
        return cell
    }
}
