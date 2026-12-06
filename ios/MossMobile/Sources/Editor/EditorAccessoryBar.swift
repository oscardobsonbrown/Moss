import UIKit

/// Floating keyboard accessory bar matching `01:33` in the recording:
/// `[ + ] [ Image ] [ Emoji ] [ @ ] [ Turn into ] [ Indent ] [ Outdent ] ... [ Dismiss Keyboard ]`
public final class EditorAccessoryBar: UIInputView {
    public var onInsertBlock: (() -> Void)?
    public var onInsertImage: (() -> Void)?
    public var onPickEmoji: (() -> Void)?
    public var onInsertMention: (() -> Void)?
    public var onTurnInto: (() -> Void)?
    public var onIndent: (() -> Void)?
    public var onOutdent: (() -> Void)?
    public var onDismissKeyboard: (() -> Void)?

    public init() {
        super.init(frame: CGRect(x: 0, y: 0, width: 390, height: 50), inputViewStyle: .keyboard)
        allowsSelfSizing = true
        setup()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func setup() {
        let glass = MossGlass.makeGlassView(style: .regular, interactive: true, cornerRadius: 22)
        glass.translatesAutoresizingMaskIntoConstraints = false
        addSubview(glass)

        let leftScroll = UIScrollView()
        leftScroll.translatesAutoresizingMaskIntoConstraints = false
        leftScroll.showsHorizontalScrollIndicator = false

        let stack = UIStackView()
        stack.axis = .horizontal
        stack.spacing = 4
        stack.alignment = .center
        stack.translatesAutoresizingMaskIntoConstraints = false

        let actions: [(String, String, () -> Void)] = [
            ("plus", "Insert block", { [weak self] in self?.onInsertBlock?() }),
            ("images-square", "Add image", { [weak self] in self?.onInsertImage?() }),
            ("smiley", "Page icon", { [weak self] in self?.onPickEmoji?() }),
            ("link", "Link page", { [weak self] in self?.onInsertMention?() }),
            ("text-aa", "Turn into", { [weak self] in self?.onTurnInto?() }),
            ("arrow-line-right", "Indent", { [weak self] in self?.onIndent?() }),
            ("arrow-line-left", "Outdent", { [weak self] in self?.onOutdent?() })
        ]
        for (icon, label, handler) in actions {
            stack.addArrangedSubview(makeToolButton(icon: icon, label: label, handler: handler))
        }
        leftScroll.addSubview(stack)

        let dismissBtn = makeToolButton(icon: "caret-down", label: "Hide keyboard") { [weak self] in
            self?.onDismissKeyboard?()
        }

        glass.contentView.addSubview(leftScroll)
        glass.contentView.addSubview(dismissBtn)

        NSLayoutConstraint.activate([
            glass.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            glass.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
            glass.topAnchor.constraint(equalTo: topAnchor, constant: 3),
            glass.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -5),
            glass.heightAnchor.constraint(equalToConstant: 42),

            leftScroll.leadingAnchor.constraint(equalTo: glass.contentView.leadingAnchor, constant: 6),
            leftScroll.trailingAnchor.constraint(equalTo: dismissBtn.leadingAnchor, constant: -4),
            leftScroll.topAnchor.constraint(equalTo: glass.contentView.topAnchor),
            leftScroll.bottomAnchor.constraint(equalTo: glass.contentView.bottomAnchor),

            stack.leadingAnchor.constraint(equalTo: leftScroll.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: leftScroll.trailingAnchor),
            stack.topAnchor.constraint(equalTo: leftScroll.topAnchor),
            stack.bottomAnchor.constraint(equalTo: leftScroll.bottomAnchor),
            stack.heightAnchor.constraint(equalTo: leftScroll.heightAnchor),

            dismissBtn.trailingAnchor.constraint(equalTo: glass.contentView.trailingAnchor, constant: -6),
            dismissBtn.centerYAnchor.constraint(equalTo: glass.contentView.centerYAnchor)
        ])
    }

    private func makeToolButton(icon: String, label: String, handler: @escaping () -> Void) -> UIButton {
        let btn = UIButton(type: .system)
        btn.setImage(MossIcons.phosphor(icon, size: 19), for: .normal)
        btn.tintColor = MossTheme.ink
        btn.accessibilityLabel = label
        btn.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            btn.widthAnchor.constraint(equalToConstant: 38),
            btn.heightAnchor.constraint(equalToConstant: 36)
        ])
        btn.addAction(UIAction { _ in
            MossHaptics.tap()
            handler()
        }, for: .touchUpInside)
        return btn
    }
}

/// Slash `/` or `+` Block Picker Sheet for inserting or turning blocks into core Moss block types.
public final class BlockPickerSheetViewController: UIViewController {
    public var onSelect: ((BlockKind) -> Void)?
    private let titleText: String
    private let searchField = UITextField()
    private let tableView = UITableView(frame: .zero, style: .plain)

    private let supportedKinds: [BlockKind] = [
        .paragraph, .heading1, .heading2, .heading3,
        .todo, .bulletedList, .numberedList, .toggle,
        .callout, .quote, .code, .divider,
        .childPage, .simpleTable, .image, .bookmark,
        .tableOfContents, .equation
    ]
    private var filtered: [BlockKind] = []

    public init(title: String = "Insert block") {
        self.titleText = title
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        filtered = supportedKinds

        let titleLbl = UILabel()
        titleLbl.text = titleText
        titleLbl.font = MossTheme.uiFont(size: 16.5, weight: .semibold)
        titleLbl.textColor = MossTheme.ink
        titleLbl.translatesAutoresizingMaskIntoConstraints = false

        searchField.translatesAutoresizingMaskIntoConstraints = false
        searchField.backgroundColor = MossTheme.groupedRowBg
        searchField.layer.cornerRadius = 11
        searchField.layer.cornerCurve = .continuous
        searchField.font = MossTheme.uiFont(size: 15)
        searchField.textColor = MossTheme.ink
        searchField.leftView = UIView(frame: CGRect(x: 0, y: 0, width: 12, height: 1))
        searchField.leftViewMode = .always
        searchField.attributedPlaceholder = NSAttributedString(
            string: "Filter blocks…",
            attributes: [.foregroundColor: MossTheme.mutedInk]
        )
        searchField.addTarget(self, action: #selector(filterChanged), for: .editingChanged)

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = .clear
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self

        view.addSubview(titleLbl)
        view.addSubview(searchField)
        view.addSubview(tableView)

        NSLayoutConstraint.activate([
            titleLbl.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 16),
            titleLbl.centerXAnchor.constraint(equalTo: view.centerXAnchor),

            searchField.topAnchor.constraint(equalTo: titleLbl.bottomAnchor, constant: 12),
            searchField.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            searchField.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            searchField.heightAnchor.constraint(equalToConstant: 38),

            tableView.topAnchor.constraint(equalTo: searchField.bottomAnchor, constant: 8),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    @objc private func filterChanged() {
        let q = searchField.text?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? ""
        filtered = q.isEmpty ? supportedKinds : supportedKinds.filter { $0.label.lowercased().contains(q) }
        tableView.reloadData()
    }
}

extension BlockPickerSheetViewController: UITableViewDataSource, UITableViewDelegate {
    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        filtered.count
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
        let kind = filtered[indexPath.row]
        cell.backgroundColor = .clear
        cell.textLabel?.text = kind.label
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
        cell.textLabel?.textColor = MossTheme.ink
        cell.imageView?.image = MossIcons.phosphor(MossIcons.iconName(for: kind), size: 18)
        cell.imageView?.tintColor = MossTheme.secondaryInk
        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        let kind = filtered[indexPath.row]
        MossHaptics.tick()
        dismiss(animated: true) { [weak self] in
            self?.onSelect?(kind)
        }
    }
}
