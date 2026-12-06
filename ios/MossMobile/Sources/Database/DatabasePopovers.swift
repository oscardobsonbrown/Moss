import UIKit

/// Database View Switcher sheet matching `01:29` (`N views` + `Done` + `+ New view`).
public final class ViewSwitcherSheetViewController: UIViewController {
    public var onSelectView: ((DatabaseView) -> Void)?
    public var onCreateView: ((String, ViewKind) -> Void)?
    public var onDeleteView: ((DatabaseView) -> Void)?

    private let database: Database
    private let activeViewId: String
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)

    public init(database: Database, activeViewId: String) {
        self.database = database
        self.activeViewId = activeViewId
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg

        let titleLbl = UILabel()
        titleLbl.text = "\(database.views.count) views"
        titleLbl.font = MossTheme.uiFont(size: 16.5, weight: .semibold)
        titleLbl.textColor = MossTheme.ink
        titleLbl.translatesAutoresizingMaskIntoConstraints = false

        let doneBtn = UIButton(type: .system)
        doneBtn.setTitle("Done", for: .normal)
        doneBtn.titleLabel?.font = MossTheme.uiFont(size: 15.5, weight: .semibold)
        doneBtn.tintColor = MossTheme.accent
        doneBtn.translatesAutoresizingMaskIntoConstraints = false
        doneBtn.addAction(UIAction { [weak self] _ in self?.dismiss(animated: true) }, for: .touchUpInside)

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self

        view.addSubview(titleLbl)
        view.addSubview(doneBtn)
        view.addSubview(tableView)

        NSLayoutConstraint.activate([
            titleLbl.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 18),
            titleLbl.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            doneBtn.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -18),
            doneBtn.centerYAnchor.constraint(equalTo: titleLbl.centerYAnchor),

            tableView.topAnchor.constraint(equalTo: titleLbl.bottomAnchor, constant: 8),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    private func promptNewView() {
        let picker = UIAlertController(title: "New view", message: "Choose a layout for the new view", preferredStyle: .actionSheet)
        for kind in ViewKind.allCases {
            picker.addAction(UIAlertAction(title: kind.label, style: .default) { [weak self] _ in
                self?.dismiss(animated: true) {
                    self?.onCreateView?(kind.label, kind)
                }
            })
        }
        picker.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        present(picker, animated: true)
    }
}

extension ViewSwitcherSheetViewController: UITableViewDataSource, UITableViewDelegate {
    public func numberOfSections(in tableView: UITableView) -> Int { 2 }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        section == 0 ? database.views.count : 1
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        cell.backgroundColor = MossTheme.groupedRowBg

        if indexPath.section == 0 {
            let v = database.views[indexPath.row]
            cell.textLabel?.text = v.name
            cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
            cell.textLabel?.textColor = MossTheme.ink
            cell.imageView?.image = MossIcons.phosphor(MossIcons.iconName(for: v.kind), size: 18)
            cell.imageView?.tintColor = MossTheme.ink
            if v.id == activeViewId {
                let check = UIImageView(image: MossIcons.phosphor("check", size: 17))
                check.tintColor = MossTheme.accent
                cell.accessoryView = check
            } else {
                cell.accessoryView = nil
            }
        } else {
            cell.textLabel?.text = "New view"
            cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
            cell.textLabel?.textColor = MossTheme.accent
            cell.detailTextLabel?.text = "Table, board, gallery, calendar, chart, map and more"
            cell.detailTextLabel?.font = MossTheme.uiFont(size: 12.5)
            cell.detailTextLabel?.textColor = MossTheme.secondaryInk
            cell.imageView?.image = MossIcons.phosphor("plus", size: 18)
            cell.imageView?.tintColor = MossTheme.accent
        }
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        if indexPath.section == 0 {
            let view = database.views[indexPath.row]
            dismiss(animated: true) { [weak self] in
                self?.onSelectView?(view)
            }
        } else {
            promptNewView()
        }
    }

    public func tableView(
        _ tableView: UITableView,
        trailingSwipeActionsConfigurationForRowAt indexPath: IndexPath
    ) -> UISwipeActionsConfiguration? {
        guard indexPath.section == 0, database.views.count > 1 else { return nil }
        let view = database.views[indexPath.row]
        let del = UIContextualAction(style: .destructive, title: "Delete") { [weak self] _, _, done in
            self?.dismiss(animated: true) {
                self?.onDeleteView?(view)
            }
            done(true)
        }
        return UISwipeActionsConfiguration(actions: [del])
    }
}

/// Multi-detent (`half ↔ full`) Database Templates sheet matching `00:55–00:58`.
public final class DatabaseTemplatesSheetViewController: UIViewController {
    public var onSelectTemplate: ((DatabaseTemplate) -> Void)?
    public var onTemplateCreated: (() -> Void)?

    private let bridge: MossBridge
    private let databaseId: String
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private var templates: [DatabaseTemplate] = []

    public init(bridge: MossBridge, databaseId: String) {
        self.bridge = bridge
        self.databaseId = databaseId
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        templates = (try? bridge.listTemplates(databaseId: databaseId)) ?? []

        let titleLbl = UILabel()
        titleLbl.text = "Database templates"
        titleLbl.font = MossTheme.uiFont(size: 16.5, weight: .semibold)
        titleLbl.textColor = MossTheme.ink
        titleLbl.translatesAutoresizingMaskIntoConstraints = false

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self

        view.addSubview(titleLbl)
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            titleLbl.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 18),
            titleLbl.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            tableView.topAnchor.constraint(equalTo: titleLbl.bottomAnchor, constant: 8),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    private func promptNewTemplate() {
        let alert = UIAlertController(title: "New template", message: "Create a reusable page template for this database.", preferredStyle: .alert)
        alert.addTextField { $0.placeholder = "Template name"; $0.autocapitalizationType = .sentences }
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        alert.addAction(UIAlertAction(title: "Create", style: .default) { [weak self] _ in
            guard let self, let name = alert.textFields?.first?.text, !name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
            _ = try? self.bridge.createTemplate(databaseId: self.databaseId, name: name)
            self.templates = (try? self.bridge.listTemplates(databaseId: self.databaseId)) ?? []
            self.tableView.reloadData()
            self.onTemplateCreated?()
        })
        present(alert, animated: true)
    }
}

extension DatabaseTemplatesSheetViewController: UITableViewDataSource, UITableViewDelegate {
    public func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        "Create a reusable page template for this database."
    }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        templates.count + 1
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
        cell.backgroundColor = MossTheme.groupedRowBg
        if indexPath.row < templates.count {
            let tpl = templates[indexPath.row]
            cell.textLabel?.text = "\(tpl.icon)  \(tpl.name)"
            cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
            cell.textLabel?.textColor = MossTheme.ink
        } else {
            cell.textLabel?.text = "New template"
            cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
            cell.textLabel?.textColor = MossTheme.ink
            cell.imageView?.image = MossIcons.phosphor("plus", size: 17)
            cell.imageView?.tintColor = MossTheme.ink
        }
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        if indexPath.row < templates.count {
            let tpl = templates[indexPath.row]
            dismiss(animated: true) { [weak self] in
                self?.onSelectTemplate?(tpl)
            }
        } else {
            promptNewTemplate()
        }
    }
}
