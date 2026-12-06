import UIKit

/// Instant local FTS5 search sheet supporting current-workspace and all-workspaces scope.
public final class SearchSheetViewController: UIViewController {
    private let coordinator: MossAppCoordinator
    private let searchField = UITextField()
    private let scopeControl = UISegmentedControl(items: ["This workspace", "All workspaces"])
    private let tableView = UITableView(frame: .zero, style: .plain)
    private let emptyLabel = UILabel()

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
        loadInitialRecents()
    }

    public override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        searchField.becomeFirstResponder()
    }

    private func setupUI() {
        let searchBox = UIView()
        searchBox.backgroundColor = MossTheme.groupedRowBg
        searchBox.layer.cornerRadius = 14
        searchBox.layer.cornerCurve = .continuous
        searchBox.translatesAutoresizingMaskIntoConstraints = false

        let icon = UIImageView(image: MossIcons.phosphor("magnifying-glass", size: 17))
        icon.tintColor = MossTheme.secondaryInk
        icon.translatesAutoresizingMaskIntoConstraints = false

        searchField.translatesAutoresizingMaskIntoConstraints = false
        searchField.font = MossTheme.uiFont(size: 16)
        searchField.textColor = MossTheme.ink
        searchField.attributedPlaceholder = NSAttributedString(
            string: "Search everything",
            attributes: [.foregroundColor: MossTheme.mutedInk, .font: MossTheme.uiFont(size: 16)]
        )
        searchField.clearButtonMode = .whileEditing
        searchField.returnKeyType = .search
        searchField.addTarget(self, action: #selector(handleQueryChanged), for: .editingChanged)

        let cancelBtn = UIButton(type: .system)
        cancelBtn.translatesAutoresizingMaskIntoConstraints = false
        cancelBtn.setTitle("Done", for: .normal)
        cancelBtn.titleLabel?.font = MossTheme.uiFont(size: 15, weight: .semibold)
        cancelBtn.tintColor = MossTheme.accent
        cancelBtn.addAction(UIAction { [weak self] _ in self?.dismiss(animated: true) }, for: .touchUpInside)

        searchBox.addSubview(icon)
        searchBox.addSubview(searchField)

        scopeControl.selectedSegmentIndex = 0
        scopeControl.translatesAutoresizingMaskIntoConstraints = false
        scopeControl.setTitleTextAttributes([.font: MossTheme.uiFont(size: 13, weight: .medium)], for: .normal)
        scopeControl.addTarget(self, action: #selector(handleQueryChanged), for: .valueChanged)

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self
        tableView.keyboardDismissMode = .onDrag

        emptyLabel.text = "No matching pages or records"
        emptyLabel.font = MossTheme.uiFont(size: 15)
        emptyLabel.textColor = MossTheme.secondaryInk
        emptyLabel.textAlignment = .center
        emptyLabel.isHidden = true
        emptyLabel.translatesAutoresizingMaskIntoConstraints = false

        view.addSubview(searchBox)
        view.addSubview(cancelBtn)
        view.addSubview(scopeControl)
        view.addSubview(tableView)
        view.addSubview(emptyLabel)

        NSLayoutConstraint.activate([
            searchBox.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 18),
            searchBox.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            searchBox.heightAnchor.constraint(equalToConstant: 44),

            cancelBtn.leadingAnchor.constraint(equalTo: searchBox.trailingAnchor, constant: 10),
            cancelBtn.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            cancelBtn.centerYAnchor.constraint(equalTo: searchBox.centerYAnchor),

            icon.leadingAnchor.constraint(equalTo: searchBox.leadingAnchor, constant: 12),
            icon.centerYAnchor.constraint(equalTo: searchBox.centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: 18),
            icon.heightAnchor.constraint(equalToConstant: 18),

            searchField.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 8),
            searchField.trailingAnchor.constraint(equalTo: searchBox.trailingAnchor, constant: -8),
            searchField.topAnchor.constraint(equalTo: searchBox.topAnchor),
            searchField.bottomAnchor.constraint(equalTo: searchBox.bottomAnchor),

            scopeControl.topAnchor.constraint(equalTo: searchBox.bottomAnchor, constant: 12),
            scopeControl.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            scopeControl.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),

            tableView.topAnchor.constraint(equalTo: scopeControl.bottomAnchor, constant: 10),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            emptyLabel.centerXAnchor.constraint(equalTo: tableView.centerXAnchor),
            emptyLabel.topAnchor.constraint(equalTo: tableView.topAnchor, constant: 48)
        ])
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
        let wsFilter = scopeControl.selectedSegmentIndex == 0 ? coordinator.activeWorkspaceId : nil
        hits = (try? coordinator.bridge.search(query: q, workspaceId: wsFilter)) ?? []
        emptyLabel.isHidden = !hits.isEmpty
        tableView.reloadData()
    }
}

extension SearchSheetViewController: UITableViewDataSource, UITableViewDelegate {
    private var showingQuery: Bool {
        !(searchField.text?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
    }

    public func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        showingQuery ? "Results" : "Recent Pages"
    }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        showingQuery ? hits.count : recentNodes.count
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "SearchCell")
            ?? UITableViewCell(style: .subtitle, reuseIdentifier: "SearchCell")
        cell.backgroundColor = .clear
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
        cell.textLabel?.textColor = MossTheme.ink
        cell.detailTextLabel?.font = MossTheme.uiFont(size: 13)
        cell.detailTextLabel?.textColor = MossTheme.secondaryInk
        cell.imageView?.tintColor = MossTheme.secondaryInk

        if showingQuery {
            let hit = hits[indexPath.row]
            cell.textLabel?.text = hit.title.isEmpty ? "Untitled" : hit.title
            cell.detailTextLabel?.text = hit.snippet.isEmpty ? hit.kind.rawValue.capitalized : hit.snippet
            cell.imageView?.image = MossIcons.phosphor(hit.kind == .database ? "table" : "file-text", size: 18)
        } else {
            let node = recentNodes[indexPath.row]
            cell.textLabel?.text = node.page.displayTitle
            cell.detailTextLabel?.text = node.page.kind.rawValue.capitalized
            cell.imageView?.image = MossIcons.phosphor(node.page.kind == .database ? "table" : "file-text", size: 18)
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
