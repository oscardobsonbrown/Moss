import UIKit

/// Local People list (D39: no accounts or invitations; used for Person database properties).
public final class PeopleViewController: UIViewController {
    private let coordinator: MossAppCoordinator
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private var people: [LocalPerson] = []

    public init(coordinator: MossAppCoordinator) {
        self.coordinator = coordinator
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.canvas
        setupUI()
        reload()
    }

    private func setupUI() {
        let topBar = UIView()
        topBar.translatesAutoresizingMaskIntoConstraints = false

        let backBtn = UIButton(type: .system)
        backBtn.translatesAutoresizingMaskIntoConstraints = false
        backBtn.setImage(MossIcons.phosphor("caret-left", size: 20), for: .normal)
        backBtn.tintColor = MossTheme.ink
        backBtn.addAction(UIAction { [weak self] _ in
            self?.navigationController?.popViewController(animated: true)
        }, for: .touchUpInside)

        let titleLbl = UILabel()
        titleLbl.translatesAutoresizingMaskIntoConstraints = false
        titleLbl.text = "People"
        titleLbl.font = MossTheme.uiFont(size: 17, weight: .semibold)
        titleLbl.textColor = MossTheme.ink

        let addBtn = UIButton(type: .system)
        addBtn.translatesAutoresizingMaskIntoConstraints = false
        addBtn.setImage(MossIcons.phosphor("plus", size: 20), for: .normal)
        addBtn.tintColor = MossTheme.accent
        addBtn.addAction(UIAction { [weak self] _ in self?.promptAddPerson() }, for: .touchUpInside)

        topBar.addSubview(backBtn)
        topBar.addSubview(titleLbl)
        topBar.addSubview(addBtn)

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = MossTheme.canvas
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self

        view.addSubview(topBar)
        view.addSubview(tableView)

        NSLayoutConstraint.activate([
            topBar.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            topBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            topBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            topBar.heightAnchor.constraint(equalToConstant: 48),

            backBtn.leadingAnchor.constraint(equalTo: topBar.leadingAnchor, constant: 10),
            backBtn.centerYAnchor.constraint(equalTo: topBar.centerYAnchor),
            backBtn.widthAnchor.constraint(equalToConstant: 40),
            backBtn.heightAnchor.constraint(equalToConstant: 40),

            titleLbl.centerXAnchor.constraint(equalTo: topBar.centerXAnchor),
            titleLbl.centerYAnchor.constraint(equalTo: topBar.centerYAnchor),

            addBtn.trailingAnchor.constraint(equalTo: topBar.trailingAnchor, constant: -12),
            addBtn.centerYAnchor.constraint(equalTo: topBar.centerYAnchor),
            addBtn.widthAnchor.constraint(equalToConstant: 40),
            addBtn.heightAnchor.constraint(equalToConstant: 40),

            tableView.topAnchor.constraint(equalTo: topBar.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    private func reload() {
        people = (try? coordinator.bridge.mobilePrefs().people) ?? []
        tableView.reloadData()
    }

    private func promptAddPerson() {
        let alert = UIAlertController(title: "Add Person", message: "Local person for database assignments.", preferredStyle: .alert)
        alert.addTextField { $0.placeholder = "Full name"; $0.autocapitalizationType = .words }
        alert.addTextField { $0.placeholder = "Role (optional)"; $0.autocapitalizationType = .words }
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        alert.addAction(UIAlertAction(title: "Add", style: .default) { [weak self] _ in
            guard let self, let name = alert.textFields?.first?.text, !name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
            let role = alert.textFields?.last?.text ?? "Member"
            _ = try? self.coordinator.bridge.addPerson(name: name, email: "", role: role.isEmpty ? "Member" : role)
            self.reload()
        })
        present(alert, animated: true)
    }
}

extension PeopleViewController: UITableViewDataSource, UITableViewDelegate {
    public func tableView(_ tableView: UITableView, titleForFooterInSection section: Int) -> String? {
        "Local people are stored on device for assigning responsibility in database Person properties."
    }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        people.count
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        let person = people[indexPath.row]
        cell.backgroundColor = MossTheme.surface
        cell.textLabel?.text = person.name
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
        cell.textLabel?.textColor = MossTheme.ink
        cell.detailTextLabel?.text = person.role
        cell.detailTextLabel?.font = MossTheme.uiFont(size: 13)
        cell.detailTextLabel?.textColor = MossTheme.secondaryInk
        cell.selectionStyle = .none
        return cell
    }

    public func tableView(
        _ tableView: UITableView,
        commit editingStyle: UITableViewCell.EditingStyle,
        forRowAt indexPath: IndexPath
    ) {
        if editingStyle == .delete {
            try? coordinator.bridge.removePerson(id: people[indexPath.row].id)
            reload()
        }
    }
}
