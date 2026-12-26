import UIKit

/// Modal Trash sheet matching the recording (`Trash` + `Done` + `Search pages in Trash` + Restore).
public final class TrashSheetViewController: UIViewController {
    private let coordinator: MossAppCoordinator
    private let searchField = UITextField()
    private let tableView = UITableView(frame: .zero, style: .plain)
    private let emptyLabel = UILabel()
    private var pages: [Page] = []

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
        reload()
    }

    private func setupUI() {
        let titleLbl = UILabel()
        titleLbl.translatesAutoresizingMaskIntoConstraints = false
        titleLbl.text = "Trash"
        titleLbl.font = MossTheme.uiFont(size: 17, weight: .semibold)
        titleLbl.textColor = MossTheme.ink

        let doneBtn = UIButton(type: .system)
        doneBtn.translatesAutoresizingMaskIntoConstraints = false
        doneBtn.setTitle("Done", for: .normal)
        doneBtn.titleLabel?.font = MossTheme.uiFont(size: 15.5, weight: .semibold)
        doneBtn.tintColor = MossTheme.accent
        doneBtn.addAction(UIAction { [weak self] _ in self?.dismiss(animated: true) }, for: .touchUpInside)

        let searchBox = UIView()
        searchBox.translatesAutoresizingMaskIntoConstraints = false
        searchBox.backgroundColor = MossTheme.groupedRowBg
        searchBox.layer.cornerRadius = 12
        searchBox.layer.cornerCurve = .continuous

        let searchIcon = UIImageView(image: MossIcons.phosphor("magnifying-glass", size: 16))
        searchIcon.tintColor = MossTheme.secondaryInk
        searchIcon.translatesAutoresizingMaskIntoConstraints = false

        searchField.translatesAutoresizingMaskIntoConstraints = false
        searchField.font = MossTheme.uiFont(size: 15)
        searchField.textColor = MossTheme.ink
        searchField.attributedPlaceholder = NSAttributedString(
            string: "Search pages in Trash",
            attributes: [.foregroundColor: MossTheme.mutedInk, .font: MossTheme.uiFont(size: 15)]
        )
        searchField.addTarget(self, action: #selector(handleSearchChanged), for: .editingChanged)

        searchBox.addSubview(searchIcon)
        searchBox.addSubview(searchField)

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self

        emptyLabel.translatesAutoresizingMaskIntoConstraints = false
        emptyLabel.text = "Trash is empty.\nDeleted pages are kept for 30 days."
        emptyLabel.numberOfLines = 0
        emptyLabel.textAlignment = .center
        emptyLabel.font = MossTheme.uiFont(size: 14.5)
        emptyLabel.textColor = MossTheme.secondaryInk

        view.addSubview(titleLbl)
        view.addSubview(doneBtn)
        view.addSubview(searchBox)
        view.addSubview(tableView)
        view.addSubview(emptyLabel)

        NSLayoutConstraint.activate([
            titleLbl.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 18),
            titleLbl.centerXAnchor.constraint(equalTo: view.centerXAnchor),

            doneBtn.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -18),
            doneBtn.centerYAnchor.constraint(equalTo: titleLbl.centerYAnchor),

            searchBox.topAnchor.constraint(equalTo: titleLbl.bottomAnchor, constant: 14),
            searchBox.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            searchBox.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            searchBox.heightAnchor.constraint(equalToConstant: 40),

            searchIcon.leadingAnchor.constraint(equalTo: searchBox.leadingAnchor, constant: 12),
            searchIcon.centerYAnchor.constraint(equalTo: searchBox.centerYAnchor),
            searchIcon.widthAnchor.constraint(equalToConstant: 16),
            searchIcon.heightAnchor.constraint(equalToConstant: 16),

            searchField.leadingAnchor.constraint(equalTo: searchIcon.trailingAnchor, constant: 8),
            searchField.trailingAnchor.constraint(equalTo: searchBox.trailingAnchor, constant: -10),
            searchField.topAnchor.constraint(equalTo: searchBox.topAnchor),
            searchField.bottomAnchor.constraint(equalTo: searchBox.bottomAnchor),

            tableView.topAnchor.constraint(equalTo: searchBox.bottomAnchor, constant: 10),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            emptyLabel.centerXAnchor.constraint(equalTo: tableView.centerXAnchor),
            emptyLabel.topAnchor.constraint(equalTo: tableView.topAnchor, constant: 56)
        ])
    }

    @objc private func handleSearchChanged() {
        reload()
    }

    private func reload() {
        let q = searchField.text ?? ""
        pages = (try? coordinator.bridge.listTrash(workspaceId: coordinator.activeWorkspaceId, query: q)) ?? []
        emptyLabel.isHidden = !pages.isEmpty
        tableView.reloadData()
    }
}

extension TrashSheetViewController: UITableViewDataSource, UITableViewDelegate {
    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        pages.count
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        let pg = pages[indexPath.row]
        cell.backgroundColor = .clear
        cell.textLabel?.text = pg.displayTitle
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
        cell.textLabel?.textColor = MossTheme.ink
        cell.detailTextLabel?.text = "Tap to restore"
        cell.detailTextLabel?.font = MossTheme.uiFont(size: 12.5)
        cell.detailTextLabel?.textColor = MossTheme.secondaryInk
        cell.imageView?.image = MossIcons.phosphor("arrow-clockwise", size: 18)
        cell.imageView?.tintColor = MossTheme.accent
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let pg = pages[indexPath.row]
        try? coordinator.bridge.restorePage(pageId: pg.id)
        MossHaptics.success()
        coordinator.notifyDataChanged()
        reload()
    }
}
