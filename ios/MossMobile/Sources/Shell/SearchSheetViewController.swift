import UIKit

/// Instant local FTS5 search sheet supporting current-workspace and all-workspaces scope.
public final class SearchSheetViewController: UIViewController {
    private let coordinator: MossAppCoordinator
    private let searchBox = UIView()
    private let searchField = UITextField()
    private let thisWorkspaceBtn = UIButton(type: .system)
    private let allWorkspacesBtn = UIButton(type: .system)
    private let tableView = UITableView(frame: .zero, style: .plain)
    private let emptyLabel = UILabel()

    private var searchAllWorkspaces = false
    private var hits: [SearchHit] = []
    private var recentNodes: [SidebarNode] = []

    public init(coordinator: MossAppCoordinator) {
        self.coordinator = coordinator
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        setupUI()
        updateScopePills()
        loadInitialRecents()
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: SearchSheetViewController, _) in
            self.searchBox.layer.borderColor = MossTheme.hairline.resolvedColor(with: self.traitCollection).cgColor
        }
    }

    public override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        searchField.becomeFirstResponder()
    }

    private func setupUI() {
        searchBox.backgroundColor = MossTheme.card
        searchBox.layer.cornerRadius = 22
        searchBox.layer.cornerCurve = .continuous
        searchBox.layer.borderWidth = 1
        searchBox.layer.borderColor = MossTheme.hairline.cgColor
        searchBox.translatesAutoresizingMaskIntoConstraints = false
        searchBox.setContentHuggingPriority(.defaultLow, for: .horizontal)

        let icon = UIImageView(image: MossIcons.phosphor("magnifying-glass", size: 17))
        icon.tintColor = MossTheme.secondaryInk
        icon.translatesAutoresizingMaskIntoConstraints = false

        searchField.translatesAutoresizingMaskIntoConstraints = false
        searchField.font = MossTheme.uiFont(size: 16)
        searchField.textColor = MossTheme.ink
        searchField.tintColor = MossTheme.accent
        searchField.attributedPlaceholder = NSAttributedString(
            string: "Search everything",
            attributes: [.foregroundColor: MossTheme.mutedInk, .font: MossTheme.uiFont(size: 16)]
        )
        searchField.clearButtonMode = .whileEditing
        searchField.returnKeyType = .search
        searchField.setContentHuggingPriority(.defaultLow, for: .horizontal)
        searchField.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        searchField.addTarget(self, action: #selector(handleQueryChanged), for: .editingChanged)

        searchBox.addSubview(icon)
        searchBox.addSubview(searchField)

        let closeBtn = MossGlass.makeCircleButton(
            iconName: "x",
            iconSize: 16,
            diameter: 40,
            accessibilityLabel: "Done"
        )
        closeBtn.setContentHuggingPriority(.required, for: .horizontal)
        closeBtn.setContentCompressionResistancePriority(.required, for: .horizontal)
        closeBtn.addAction(UIAction { [weak self] _ in self?.dismiss(animated: true) }, for: .touchUpInside)

        thisWorkspaceBtn.translatesAutoresizingMaskIntoConstraints = false
        thisWorkspaceBtn.addAction(UIAction { [weak self] _ in
            guard let self, self.searchAllWorkspaces else { return }
            MossHaptics.tick()
            self.searchAllWorkspaces = false
            self.updateScopePills()
            self.handleQueryChanged()
        }, for: .touchUpInside)

        allWorkspacesBtn.translatesAutoresizingMaskIntoConstraints = false
        allWorkspacesBtn.addAction(UIAction { [weak self] _ in
            guard let self, !self.searchAllWorkspaces else { return }
            MossHaptics.tick()
            self.searchAllWorkspaces = true
            self.updateScopePills()
            self.handleQueryChanged()
        }, for: .touchUpInside)

        let scopeStack = UIStackView(arrangedSubviews: [thisWorkspaceBtn, allWorkspacesBtn])
        scopeStack.axis = .horizontal
        scopeStack.spacing = 8
        scopeStack.alignment = .center
        scopeStack.translatesAutoresizingMaskIntoConstraints = false

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.separatorInset = UIEdgeInsets(top: 0, left: 52, bottom: 0, right: 16)
        tableView.sectionHeaderTopPadding = 0
        tableView.rowHeight = 54
        tableView.estimatedRowHeight = 54
        tableView.dataSource = self
        tableView.delegate = self
        tableView.keyboardDismissMode = .onDrag
        tableView.register(SearchResultCell.self, forCellReuseIdentifier: SearchResultCell.reuseId)

        emptyLabel.text = "No matching pages or records"
        emptyLabel.font = MossTheme.uiFont(size: 15)
        emptyLabel.textColor = MossTheme.secondaryInk
        emptyLabel.textAlignment = .center
        emptyLabel.isHidden = true
        emptyLabel.translatesAutoresizingMaskIntoConstraints = false

        view.addSubview(searchBox)
        view.addSubview(closeBtn)
        view.addSubview(scopeStack)
        view.addSubview(tableView)
        view.addSubview(emptyLabel)

        NSLayoutConstraint.activate([
            searchBox.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 20),
            searchBox.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            searchBox.heightAnchor.constraint(equalToConstant: 44),

            closeBtn.leadingAnchor.constraint(equalTo: searchBox.trailingAnchor, constant: 10),
            closeBtn.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            closeBtn.centerYAnchor.constraint(equalTo: searchBox.centerYAnchor),

            icon.leadingAnchor.constraint(equalTo: searchBox.leadingAnchor, constant: 14),
            icon.centerYAnchor.constraint(equalTo: searchBox.centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: 17),
            icon.heightAnchor.constraint(equalToConstant: 17),

            searchField.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 9),
            searchField.trailingAnchor.constraint(equalTo: searchBox.trailingAnchor, constant: -10),
            searchField.topAnchor.constraint(equalTo: searchBox.topAnchor),
            searchField.bottomAnchor.constraint(equalTo: searchBox.bottomAnchor),

            scopeStack.topAnchor.constraint(equalTo: searchBox.bottomAnchor, constant: 12),
            scopeStack.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            scopeStack.trailingAnchor.constraint(lessThanOrEqualTo: view.trailingAnchor, constant: -16),

            tableView.topAnchor.constraint(equalTo: scopeStack.bottomAnchor, constant: 10),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            emptyLabel.centerXAnchor.constraint(equalTo: tableView.centerXAnchor),
            emptyLabel.topAnchor.constraint(equalTo: tableView.topAnchor, constant: 48)
        ])
    }

    private func updateScopePills() {
        applyScopeStyle(to: thisWorkspaceBtn, title: "This workspace", active: !searchAllWorkspaces)
        applyScopeStyle(to: allWorkspacesBtn, title: "All workspaces", active: searchAllWorkspaces)
    }

    private func applyScopeStyle(to button: UIButton, title: String, active: Bool) {
        var cfg = UIButton.Configuration.filled()
        cfg.cornerStyle = .capsule
        cfg.baseBackgroundColor = active ? MossTheme.elevated : .clear
        cfg.baseForegroundColor = active ? MossTheme.ink : MossTheme.secondaryInk
        cfg.background.strokeColor = MossTheme.hairline
        cfg.background.strokeWidth = 1
        cfg.contentInsets = NSDirectionalEdgeInsets(top: 6, leading: 12, bottom: 6, trailing: 12)
        var attr = AttributedString(title)
        attr.font = MossTheme.uiFont(size: 13, weight: active ? .semibold : .medium)
        cfg.attributedTitle = attr
        button.configuration = cfg
    }

    private func loadInitialRecents() {
        if let snap = try? coordinator.bridge.homeSnapshot(workspaceId: coordinator.activeWorkspaceId) {
            recentNodes = snap.recents
        }
        tableView.reloadData()
    }

    @objc private func handleQueryChanged() {
        let q = searchField.text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if q.isEmpty {
            hits = []
            emptyLabel.isHidden = true
            tableView.reloadData()
            return
        }
        let wsFilter = searchAllWorkspaces ? nil : coordinator.activeWorkspaceId
        hits = (try? coordinator.bridge.search(query: q, workspaceId: wsFilter)) ?? []
        emptyLabel.isHidden = !hits.isEmpty
        tableView.reloadData()
    }
}

extension SearchSheetViewController: UITableViewDataSource, UITableViewDelegate {
    private var showingQuery: Bool {
        !(searchField.text?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
    }

    public func tableView(_ tableView: UITableView, heightForHeaderInSection section: Int) -> CGFloat {
        let count = showingQuery ? hits.count : recentNodes.count
        return count > 0 ? 30 : 0
    }

    public func tableView(_ tableView: UITableView, viewForHeaderInSection section: Int) -> UIView? {
        let count = showingQuery ? hits.count : recentNodes.count
        guard count > 0 else { return nil }
        let header = UIView()
        header.backgroundColor = MossTheme.groupedSheetBg
        let label = UILabel()
        label.text = showingQuery ? "Results" : "Recent"
        label.font = MossTheme.uiFont(size: 13, weight: .semibold)
        label.textColor = MossTheme.mutedInk
        label.translatesAutoresizingMaskIntoConstraints = false
        header.addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: header.leadingAnchor, constant: 18),
            label.centerYAnchor.constraint(equalTo: header.centerYAnchor)
        ])
        return header
    }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        showingQuery ? hits.count : recentNodes.count
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        guard let cell = tableView.dequeueReusableCell(withIdentifier: SearchResultCell.reuseId, for: indexPath) as? SearchResultCell else {
            return UITableViewCell()
        }
        if showingQuery {
            let hit = hits[indexPath.row]
            cell.configure(
                emoji: "",
                fallbackIcon: hit.kind == .database ? "table" : "file-text",
                title: hit.title.isEmpty ? "Untitled" : hit.title,
                subtitle: hit.snippet.isEmpty ? hit.kind.rawValue.capitalized : hit.snippet
            )
        } else {
            let node = recentNodes[indexPath.row]
            cell.configure(
                emoji: node.page.icon,
                fallbackIcon: node.page.kind == .database ? "table" : "file-text",
                title: node.page.displayTitle,
                subtitle: node.page.kind.rawValue.capitalized
            )
        }
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let pageId = showingQuery ? hits[indexPath.row].pageId : recentNodes[indexPath.row].page.id
        dismiss(animated: true) { [weak self] in
            self?.coordinator.openPage(pageId: pageId)
        }
    }
}

private final class SearchResultCell: UITableViewCell {
    static let reuseId = "SearchResultCell"
    private let iconView = UIImageView()
    private let emojiLabel = UILabel()
    private let titleLabel = UILabel()
    private let subtitleLabel = UILabel()

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        backgroundColor = .clear
        contentView.backgroundColor = .clear

        iconView.contentMode = .scaleAspectFit
        iconView.tintColor = MossTheme.secondaryInk
        iconView.translatesAutoresizingMaskIntoConstraints = false

        emojiLabel.font = MossTheme.uiFont(size: 18)
        emojiLabel.textAlignment = .center
        emojiLabel.translatesAutoresizingMaskIntoConstraints = false

        titleLabel.font = MossTheme.uiFont(size: 15.5, weight: .medium)
        titleLabel.textColor = MossTheme.ink
        titleLabel.lineBreakMode = .byTruncatingTail

        subtitleLabel.font = MossTheme.uiFont(size: 12.5)
        subtitleLabel.textColor = MossTheme.secondaryInk
        subtitleLabel.lineBreakMode = .byTruncatingTail

        let textStack = UIStackView(arrangedSubviews: [titleLabel, subtitleLabel])
        textStack.axis = .vertical
        textStack.spacing = 2
        textStack.translatesAutoresizingMaskIntoConstraints = false

        contentView.addSubview(iconView)
        contentView.addSubview(emojiLabel)
        contentView.addSubview(textStack)

        NSLayoutConstraint.activate([
            iconView.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 18),
            iconView.centerYAnchor.constraint(equalTo: contentView.centerYAnchor),
            iconView.widthAnchor.constraint(equalToConstant: 20),
            iconView.heightAnchor.constraint(equalToConstant: 20),

            emojiLabel.centerXAnchor.constraint(equalTo: iconView.centerXAnchor),
            emojiLabel.centerYAnchor.constraint(equalTo: iconView.centerYAnchor),
            emojiLabel.widthAnchor.constraint(equalToConstant: 24),

            textStack.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 52),
            textStack.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -16),
            textStack.centerYAnchor.constraint(equalTo: contentView.centerYAnchor)
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func configure(emoji: String, fallbackIcon: String, title: String, subtitle: String) {
        if emoji.isEmpty {
            emojiLabel.isHidden = true
            iconView.isHidden = false
            iconView.image = MossIcons.phosphor(fallbackIcon, size: 18)
        } else {
            iconView.isHidden = true
            emojiLabel.isHidden = false
            emojiLabel.text = emoji
        }
        titleLabel.text = title
        subtitleLabel.text = subtitle
    }
}
