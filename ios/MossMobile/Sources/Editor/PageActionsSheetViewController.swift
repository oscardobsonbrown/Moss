import UIKit

/// Page `•••` Actions bottom sheet matching the recording:
/// Top `Ag Default / Ag Serif / Ag Mono` typography cards, grouped actions, destructive Move to Trash,
/// and footer edit metadata + word count.
public final class PageActionsSheetViewController: UIViewController {
    public var onFontChanged: ((PageFont) -> Void)?
    public var onSmallTextChanged: ((Bool) -> Void)?
    public var onToggleFavorite: (() -> Void)?
    public var onShare: (() -> Void)?
    public var onCopyContents: (() -> Void)?
    public var onDuplicate: (() -> Void)?
    public var onMoveToTrash: (() -> Void)?
    public var onPickIcon: (() -> Void)?
    public var onToggleCover: (() -> Void)?
    public var onOpenComments: (() -> Void)?
    public var onToggleLock: (() -> Void)?
    public var onExportMarkdown: (() -> Void)?

    private let page: Page
    private let breadcrumbText: String
    private var isFavorite: Bool
    private var isLocked: Bool
    private let wordCount: Int
    private let commentCount: Int

    private let scrollView = UIScrollView()
    private let stack = UIStackView()
    private var fontCards: [PageFont: FontStyleCard] = [:]

    public init(
        page: Page,
        breadcrumbText: String,
        isFavorite: Bool,
        isLocked: Bool,
        wordCount: Int,
        commentCount: Int
    ) {
        self.page = page
        self.breadcrumbText = breadcrumbText
        self.isFavorite = isFavorite
        self.isLocked = isLocked
        self.wordCount = wordCount
        self.commentCount = commentCount
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.groupedSheetBg
        setupLayout()
        updateSelectedFont(page.settings.font)
    }

    private func setupLayout() {
        let header = UILabel()
        header.text = "Actions"
        header.font = MossTheme.uiFont(size: 16.5, weight: .semibold)
        header.textColor = MossTheme.ink
        header.textAlignment = .center
        header.translatesAutoresizingMaskIntoConstraints = false

        scrollView.translatesAutoresizingMaskIntoConstraints = false
        scrollView.alwaysBounceVertical = true

        stack.axis = .vertical
        stack.spacing = 14
        stack.translatesAutoresizingMaskIntoConstraints = false

        view.addSubview(header)
        view.addSubview(scrollView)
        scrollView.addSubview(stack)

        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 18),
            header.centerXAnchor.constraint(equalTo: view.centerXAnchor),

            scrollView.topAnchor.constraint(equalTo: header.bottomAnchor, constant: 14),
            scrollView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            stack.topAnchor.constraint(equalTo: scrollView.topAnchor, constant: 6),
            stack.leadingAnchor.constraint(equalTo: scrollView.leadingAnchor, constant: 16),
            stack.trailingAnchor.constraint(equalTo: scrollView.trailingAnchor, constant: -16),
            stack.bottomAnchor.constraint(equalTo: scrollView.bottomAnchor, constant: -32),
            stack.widthAnchor.constraint(equalTo: scrollView.widthAnchor, constant: -32)
        ])

        // 1. Typography Cards (`Ag Default / Ag Serif / Ag Mono`)
        let fontRow = UIStackView()
        fontRow.axis = .horizontal
        fontRow.distribution = .fillEqually
        fontRow.spacing = 10
        for style in PageFont.allCases {
            let card = FontStyleCard(style: style)
            card.onTap = { [weak self] in
                MossHaptics.tick()
                self?.updateSelectedFont(style)
                self?.onFontChanged?(style)
            }
            fontCards[style] = card
            fontRow.addArrangedSubview(card)
        }
        stack.addArrangedSubview(fontRow)

        // 2. Primary actions group
        stack.addArrangedSubview(makeGroup([
            makeActionRow(
                icon: "star",
                title: isFavorite ? "Remove from Favorites" : "Add to Favorites"
            ) { [weak self] in
                self?.dismiss(animated: true) { self?.onToggleFavorite?() }
            },
            makeActionRow(icon: "arrow-up-right", title: "Share") { [weak self] in
                self?.dismiss(animated: true) { self?.onShare?() }
            },
            makeActionRow(icon: "copy", title: "Copy page contents") { [weak self] in
                self?.dismiss(animated: true) { self?.onCopyContents?() }
            },
            makeActionRow(icon: "cards", title: "Duplicate") { [weak self] in
                self?.dismiss(animated: true) { self?.onDuplicate?() }
            },
            makeActionRow(icon: "trash", title: "Move to Trash", destructive: true) { [weak self] in
                self?.dismiss(animated: true) { self?.onMoveToTrash?() }
            }
        ]))

        // 3. Appearance & Page Tools group
        stack.addArrangedSubview(makeGroup([
            makeToggleRow(icon: "text-aa", title: "Small text", isOn: page.settings.smallText) { [weak self] on in
                self?.onSmallTextChanged?(on)
            },
            makeActionRow(icon: "smiley", title: page.icon.isEmpty ? "Add icon" : "Change icon") { [weak self] in
                self?.dismiss(animated: true) { self?.onPickIcon?() }
            },
            makeActionRow(icon: "images-square", title: page.cover == nil ? "Add cover" : "Remove cover") { [weak self] in
                self?.dismiss(animated: true) { self?.onToggleCover?() }
            },
            makeActionRow(
                icon: "quotes",
                title: commentCount > 0 ? "Comments (\(commentCount))" : "Add comment"
            ) { [weak self] in
                self?.dismiss(animated: true) { self?.onOpenComments?() }
            },
            makeToggleRow(icon: "toggle-left", title: "Lock page", isOn: isLocked) { [weak self] _ in
                self?.onToggleLock?()
            }
        ]))

        // 4. Export & Breadcrumb
        stack.addArrangedSubview(makeGroup([
            makeActionRow(icon: "arrow-up-right", title: "Export Markdown") { [weak self] in
                self?.dismiss(animated: true) { self?.onExportMarkdown?() }
            }
        ]))

        // 5. Footer metadata matching recording ("Last edited / Oscar / timestamp / N words")
        let footer = UIStackView()
        footer.axis = .vertical
        footer.spacing = 4
        footer.isLayoutMarginsRelativeArrangement = true
        footer.layoutMargins = UIEdgeInsets(top: 6, left: 6, bottom: 0, right: 6)

        let pathLbl = UILabel()
        pathLbl.text = breadcrumbText.isEmpty ? "Private" : breadcrumbText
        pathLbl.font = MossTheme.uiFont(size: 12.5, weight: .medium)
        pathLbl.textColor = MossTheme.secondaryInk

        let editedLbl = UILabel()
        let dateStr = String(page.updatedAt.prefix(10))
        editedLbl.text = "Last edited by Oscar · \(dateStr)"
        editedLbl.font = MossTheme.uiFont(size: 12.5)
        editedLbl.textColor = MossTheme.mutedInk

        let wordsLbl = UILabel()
        wordsLbl.text = "\(wordCount) \(wordCount == 1 ? "word" : "words")"
        wordsLbl.font = MossTheme.uiFont(size: 12.5)
        wordsLbl.textColor = MossTheme.mutedInk

        footer.addArrangedSubview(pathLbl)
        footer.addArrangedSubview(editedLbl)
        footer.addArrangedSubview(wordsLbl)
        stack.addArrangedSubview(footer)
    }

    private func updateSelectedFont(_ style: PageFont) {
        for (key, card) in fontCards {
            card.setSelected(key == style)
        }
    }

    private func makeGroup(_ rows: [UIView]) -> UIView {
        let box = UIView()
        box.backgroundColor = MossTheme.groupedRowBg
        box.layer.cornerRadius = 14
        box.layer.cornerCurve = .continuous
        box.clipsToBounds = true

        let vStack = UIStackView()
        vStack.axis = .vertical
        vStack.translatesAutoresizingMaskIntoConstraints = false
        for (i, row) in rows.enumerated() {
            vStack.addArrangedSubview(row)
            if i < rows.count - 1 {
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

    private func makeActionRow(
        icon: String,
        title: String,
        destructive: Bool = false,
        handler: @escaping () -> Void
    ) -> UIButton {
        var cfg = UIButton.Configuration.plain()
        cfg.image = MossIcons.phosphor(icon, size: 18)
        cfg.imagePadding = 12
        cfg.baseForegroundColor = destructive ? MossTheme.destructive : MossTheme.ink
        cfg.contentInsets = NSDirectionalEdgeInsets(top: 13, leading: 16, bottom: 13, trailing: 16)
        var attr = AttributedString(title)
        attr.font = MossTheme.uiFont(size: 15.5, weight: .regular)
        cfg.attributedTitle = attr
        let btn = UIButton(configuration: cfg)
        btn.contentHorizontalAlignment = .leading
        btn.addAction(UIAction { _ in handler() }, for: .touchUpInside)
        return btn
    }

    private func makeToggleRow(
        icon: String,
        title: String,
        isOn: Bool,
        onChange: @escaping (Bool) -> Void
    ) -> UIView {
        let row = UIView()
        let iv = UIImageView(image: MossIcons.phosphor(icon, size: 18))
        iv.tintColor = MossTheme.ink
        iv.translatesAutoresizingMaskIntoConstraints = false

        let lbl = UILabel()
        lbl.text = title
        lbl.font = MossTheme.uiFont(size: 15.5)
        lbl.textColor = MossTheme.ink
        lbl.translatesAutoresizingMaskIntoConstraints = false

        let sw = UISwitch()
        sw.isOn = isOn
        sw.onTintColor = MossTheme.accent
        sw.translatesAutoresizingMaskIntoConstraints = false
        sw.addAction(UIAction { _ in onChange(sw.isOn) }, for: .valueChanged)

        row.addSubview(iv)
        row.addSubview(lbl)
        row.addSubview(sw)
        NSLayoutConstraint.activate([
            row.heightAnchor.constraint(equalToConstant: 48),
            iv.leadingAnchor.constraint(equalTo: row.leadingAnchor, constant: 16),
            iv.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            iv.widthAnchor.constraint(equalToConstant: 18),
            iv.heightAnchor.constraint(equalToConstant: 18),
            lbl.leadingAnchor.constraint(equalTo: iv.trailingAnchor, constant: 12),
            lbl.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            sw.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
            sw.centerYAnchor.constraint(equalTo: row.centerYAnchor)
        ])
        return row
    }
}

private final class FontStyleCard: UIView {
    var onTap: (() -> Void)?
    private let sampleLabel = UILabel()
    private let nameLabel = UILabel()

    init(style: PageFont) {
        super.init(frame: .zero)
        backgroundColor = MossTheme.groupedRowBg
        layer.cornerRadius = 12
        layer.cornerCurve = .continuous

        sampleLabel.text = "Ag"
        sampleLabel.font = MossTheme.pageFont(style, size: 24, weight: .semibold)
        sampleLabel.textAlignment = .center

        nameLabel.text = style.label
        nameLabel.font = MossTheme.uiFont(size: 12.5, weight: .medium)
        nameLabel.textAlignment = .center

        let stack = UIStackView(arrangedSubviews: [sampleLabel, nameLabel])
        stack.axis = .vertical
        stack.spacing = 4
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 76),
            stack.centerXAnchor.constraint(equalTo: centerXAnchor),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor)
        ])

        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func setSelected(_ selected: Bool) {
        sampleLabel.textColor = selected ? MossTheme.accent : MossTheme.ink
        nameLabel.textColor = selected ? MossTheme.accent : MossTheme.secondaryInk
        layer.borderWidth = selected ? 1.5 : 0
        layer.borderColor = selected ? MossTheme.accent.cgColor : UIColor.clear.cgColor
    }

    @objc private func tapped() { onTap?() }
}
