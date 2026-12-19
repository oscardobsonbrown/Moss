import UIKit

/// Local page & block comments sheet (D42/D104): create comment, reply, resolve/reopen.
public final class CommentsSheetViewController: UIViewController {
    private let coordinator: MossAppCoordinator
    private let workspaceId: String
    private let pageId: String
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private let inputField = UITextField()
    private var threads: [CommentThread] = []

    public init(coordinator: MossAppCoordinator, workspaceId: String, pageId: String) {
        self.coordinator = coordinator
        self.workspaceId = workspaceId
        self.pageId = pageId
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
        titleLbl.text = "Comments"
        titleLbl.font = MossTheme.uiFont(size: 16.5, weight: .semibold)
        titleLbl.textColor = MossTheme.ink
        titleLbl.translatesAutoresizingMaskIntoConstraints = false

        let doneBtn = UIButton(type: .system)
        doneBtn.setTitle("Done", for: .normal)
        doneBtn.titleLabel?.font = MossTheme.uiFont(size: 15, weight: .semibold)
        doneBtn.tintColor = MossTheme.accent
        doneBtn.translatesAutoresizingMaskIntoConstraints = false
        doneBtn.addAction(UIAction { [weak self] _ in self?.dismiss(animated: true) }, for: .touchUpInside)

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.dataSource = self
        tableView.delegate = self

        let composer = UIView()
        composer.translatesAutoresizingMaskIntoConstraints = false
        composer.backgroundColor = MossTheme.groupedRowBg
        composer.layer.cornerRadius = 14
        composer.layer.cornerCurve = .continuous

        inputField.translatesAutoresizingMaskIntoConstraints = false
        inputField.font = MossTheme.uiFont(size: 15)
        inputField.textColor = MossTheme.ink
        inputField.attributedPlaceholder = NSAttributedString(
            string: "Add a local comment…",
            attributes: [.foregroundColor: MossTheme.mutedInk]
        )

        let sendBtn = UIButton(type: .system)
        sendBtn.translatesAutoresizingMaskIntoConstraints = false
        sendBtn.setImage(MossIcons.phosphor("arrow-up", size: 17), for: .normal)
        sendBtn.tintColor = .white
        sendBtn.backgroundColor = MossTheme.accent
        sendBtn.layer.cornerRadius = 15
        sendBtn.addAction(UIAction { [weak self] _ in self?.submitComment() }, for: .touchUpInside)

        composer.addSubview(inputField)
        composer.addSubview(sendBtn)

        view.addSubview(titleLbl)
        view.addSubview(doneBtn)
        view.addSubview(tableView)
        view.addSubview(composer)

        NSLayoutConstraint.activate([
            titleLbl.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 18),
            titleLbl.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            doneBtn.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -18),
            doneBtn.centerYAnchor.constraint(equalTo: titleLbl.centerYAnchor),

            composer.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            composer.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            composer.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor, constant: -10),
            composer.heightAnchor.constraint(equalToConstant: 44),

            inputField.leadingAnchor.constraint(equalTo: composer.leadingAnchor, constant: 14),
            inputField.trailingAnchor.constraint(equalTo: sendBtn.leadingAnchor, constant: -8),
            inputField.topAnchor.constraint(equalTo: composer.topAnchor),
            inputField.bottomAnchor.constraint(equalTo: composer.bottomAnchor),

            sendBtn.trailingAnchor.constraint(equalTo: composer.trailingAnchor, constant: -7),
            sendBtn.centerYAnchor.constraint(equalTo: composer.centerYAnchor),
            sendBtn.widthAnchor.constraint(equalToConstant: 30),
            sendBtn.heightAnchor.constraint(equalToConstant: 30),

            tableView.topAnchor.constraint(equalTo: titleLbl.bottomAnchor, constant: 12),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: composer.topAnchor, constant: -8)
        ])
    }

    private func reload() {
        threads = (try? coordinator.bridge.listComments(workspaceId: workspaceId, pageId: pageId)) ?? []
        tableView.reloadData()
    }

    private func submitComment() {
        let text = inputField.text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !text.isEmpty else { return }
        _ = try? coordinator.bridge.createComment(workspaceId: workspaceId, pageId: pageId, text: text)
        inputField.text = ""
        MossHaptics.success()
        reload()
    }
}

extension CommentsSheetViewController: UITableViewDataSource, UITableViewDelegate {
    public func numberOfSections(in tableView: UITableView) -> Int { max(1, threads.count) }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        if threads.isEmpty { return 1 }
        return threads[section].messages.count + 1
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        cell.backgroundColor = MossTheme.groupedRowBg
        if threads.isEmpty {
            cell.textLabel?.text = "No comments yet"
            cell.textLabel?.font = MossTheme.uiFont(size: 14.5)
            cell.textLabel?.textColor = MossTheme.secondaryInk
            cell.selectionStyle = .none
            return cell
        }
        let thread = threads[indexPath.section]
        if indexPath.row < thread.messages.count {
            let msg = thread.messages[indexPath.row]
            cell.textLabel?.text = msg.author
            cell.textLabel?.font = MossTheme.uiFont(size: 13.5, weight: .semibold)
            cell.textLabel?.textColor = MossTheme.ink
            cell.detailTextLabel?.text = msg.text
            cell.detailTextLabel?.font = MossTheme.uiFont(size: 14.5)
            cell.detailTextLabel?.textColor = thread.resolved ? MossTheme.mutedInk : MossTheme.ink
            cell.detailTextLabel?.numberOfLines = 0
            cell.selectionStyle = .none
        } else {
            cell.textLabel?.text = thread.resolved ? "Reopen thread" : "Resolve thread"
            cell.textLabel?.font = MossTheme.uiFont(size: 14, weight: .medium)
            cell.textLabel?.textColor = MossTheme.accent
        }
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard !threads.isEmpty else { return }
        let thread = threads[indexPath.section]
        if indexPath.row == thread.messages.count {
            try? coordinator.bridge.resolveComment(
                workspaceId: workspaceId,
                threadId: thread.id,
                resolved: !thread.resolved
            )
            MossHaptics.tick()
            reload()
        }
    }
}
