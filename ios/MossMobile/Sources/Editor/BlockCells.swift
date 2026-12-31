import UIKit

/// UITextView subclass that notifies when Backspace is pressed on an empty block.
public final class MossEditableTextView: UITextView {
    public var onDeleteBackwardWhenEmpty: (() -> Void)?

    public override func deleteBackward() {
        if text.isEmpty {
            onDeleteBackwardWhenEmpty?()
        }
        super.deleteBackward()
    }
}

/// Self-sizing TextKit 2 cell for all editable text/list/callout/quote/code/todo/toggle blocks.
public final class BlockTextCell: UITableViewCell, UITextViewDelegate {
    public static let reuseId = "BlockTextCell"

    public var onTextChanged: ((String) -> Void)?
    public var onHeightChanged: (() -> Void)?
    public var onReturnPressed: (() -> Void)?
    public var onBackspaceEmpty: (() -> Void)?
    public var onSlashTriggered: (() -> Void)?
    public var onToggleTodo: (() -> Void)?
    public var onToggleExpand: (() -> Void)?
    public var onBeginEditing: ((UITextView) -> Void)?

    private let cardBg = UIView()
    private let quoteBar = UIView()
    private let prefixButton = UIButton(type: .custom)
    private let prefixLabel = UILabel()
    private let langLabel = UILabel()
    public let textView = MossEditableTextView()
    private let toggleBodyLabel = UILabel()

    private var indentConstraint: NSLayoutConstraint?
    private var prefixLeadingConstraint: NSLayoutConstraint?
    private var prefixWidthConstraint: NSLayoutConstraint?
    private var textGapConstraint: NSLayoutConstraint?
    private var textTrailingConstraint: NSLayoutConstraint?
    private var textTopConstraint: NSLayoutConstraint?
    private var toggleBottomConstraint: NSLayoutConstraint?
    private var topPaddingConstraint: NSLayoutConstraint?
    private var bottomPaddingConstraint: NSLayoutConstraint?

    private var currentKind: BlockKind = .paragraph
    private var currentSettings: PageSettings = PageSettings()
    private var isUpdatingProgrammatically = false

    public override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear
        contentView.backgroundColor = .clear
        setupViews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func setupViews() {
        cardBg.translatesAutoresizingMaskIntoConstraints = false
        cardBg.layer.cornerRadius = 10
        cardBg.layer.cornerCurve = .continuous
        contentView.addSubview(cardBg)

        quoteBar.translatesAutoresizingMaskIntoConstraints = false
        quoteBar.backgroundColor = MossTheme.ink
        quoteBar.layer.cornerRadius = 1.5
        quoteBar.isHidden = true
        cardBg.addSubview(quoteBar)

        prefixButton.translatesAutoresizingMaskIntoConstraints = false
        prefixButton.tintColor = MossTheme.secondaryInk
        prefixButton.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            MossHaptics.tick()
            if self.currentKind == .todo {
                self.onToggleTodo?()
            } else if self.currentKind == .toggle {
                self.onToggleExpand?()
            }
        }, for: .touchUpInside)

        prefixLabel.translatesAutoresizingMaskIntoConstraints = false
        prefixLabel.textAlignment = .center
        prefixLabel.textColor = MossTheme.secondaryInk

        langLabel.translatesAutoresizingMaskIntoConstraints = false
        langLabel.font = MossTheme.monoFont(size: 11, weight: .medium)
        langLabel.textColor = MossTheme.secondaryInk
        langLabel.isHidden = true

        textView.translatesAutoresizingMaskIntoConstraints = false
        textView.backgroundColor = .clear
        textView.isScrollEnabled = false
        textView.textContainerInset = .zero
        textView.textContainer.lineFragmentPadding = 0
        textView.delegate = self
        textView.onDeleteBackwardWhenEmpty = { [weak self] in
            self?.onBackspaceEmpty?()
        }

        toggleBodyLabel.translatesAutoresizingMaskIntoConstraints = false
        toggleBodyLabel.numberOfLines = 0
        toggleBodyLabel.font = MossTheme.uiFont(size: 14.5)
        toggleBodyLabel.textColor = MossTheme.secondaryInk
        toggleBodyLabel.isHidden = true

        cardBg.addSubview(prefixButton)
        cardBg.addSubview(prefixLabel)
        cardBg.addSubview(langLabel)
        cardBg.addSubview(textView)
        cardBg.addSubview(toggleBodyLabel)

        let indent = cardBg.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 20)
        indentConstraint = indent
        let prefixLead = prefixButton.leadingAnchor.constraint(equalTo: cardBg.leadingAnchor, constant: 0)
        prefixLeadingConstraint = prefixLead
        let prefixW = prefixButton.widthAnchor.constraint(equalToConstant: 0)
        prefixWidthConstraint = prefixW
        let textGap = textView.leadingAnchor.constraint(equalTo: prefixButton.trailingAnchor, constant: 0)
        textGapConstraint = textGap
        let textTrail = textView.trailingAnchor.constraint(equalTo: cardBg.trailingAnchor, constant: 0)
        textTrailingConstraint = textTrail
        let textTop = textView.topAnchor.constraint(equalTo: cardBg.topAnchor, constant: 4)
        textTopConstraint = textTop
        let toggleBot = toggleBodyLabel.bottomAnchor.constraint(equalTo: cardBg.bottomAnchor, constant: -4)
        toggleBottomConstraint = toggleBot
        let topPad = cardBg.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 2)
        topPaddingConstraint = topPad
        let botPad = cardBg.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -2)
        bottomPaddingConstraint = botPad

        NSLayoutConstraint.activate([
            indent,
            cardBg.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -20),
            topPad,
            botPad,

            quoteBar.leadingAnchor.constraint(equalTo: cardBg.leadingAnchor, constant: 0),
            quoteBar.topAnchor.constraint(equalTo: cardBg.topAnchor, constant: 4),
            quoteBar.bottomAnchor.constraint(equalTo: cardBg.bottomAnchor, constant: -4),
            quoteBar.widthAnchor.constraint(equalToConstant: 3),

            prefixLead,
            prefixButton.topAnchor.constraint(equalTo: textView.topAnchor, constant: -1),
            prefixButton.heightAnchor.constraint(equalToConstant: 24),
            prefixW,

            prefixLabel.centerXAnchor.constraint(equalTo: prefixButton.centerXAnchor),
            prefixLabel.centerYAnchor.constraint(equalTo: prefixButton.centerYAnchor),

            langLabel.topAnchor.constraint(equalTo: cardBg.topAnchor, constant: 8),
            langLabel.trailingAnchor.constraint(equalTo: cardBg.trailingAnchor, constant: -12),

            textGap,
            textTrail,
            textTop,

            toggleBodyLabel.leadingAnchor.constraint(equalTo: textView.leadingAnchor),
            toggleBodyLabel.trailingAnchor.constraint(equalTo: textView.trailingAnchor),
            toggleBodyLabel.topAnchor.constraint(equalTo: textView.bottomAnchor, constant: 4),
            toggleBot
        ])
    }

    public func configure(
        block: Block,
        listIndex: Int,
        settings: PageSettings,
        isLocked: Bool,
        accessoryBar: UIView?
    ) {
        currentKind = block.kind
        currentSettings = settings
        isUpdatingProgrammatically = true
        defer { isUpdatingProgrammatically = false }

        textView.isEditable = !isLocked
        textView.inputAccessoryView = isLocked ? nil : accessoryBar
        indentConstraint?.constant = 20 + CGFloat(min(block.depth, 5)) * 20

        // Reset defaults — ordinary blocks sit flush on the 20pt page content edge (D92)
        cardBg.backgroundColor = .clear
        cardBg.layer.borderWidth = 0
        quoteBar.isHidden = true
        prefixButton.isHidden = true
        prefixLabel.isHidden = true
        langLabel.isHidden = true
        toggleBodyLabel.isHidden = true
        toggleBodyLabel.text = nil
        prefixLeadingConstraint?.constant = 0
        prefixWidthConstraint?.constant = 0
        textGapConstraint?.constant = 0
        textTrailingConstraint?.constant = 0
        textTopConstraint?.constant = 4
        toggleBottomConstraint?.constant = -4
        topPaddingConstraint?.constant = 2
        bottomPaddingConstraint?.constant = -2

        var font = MossTheme.pageFont(settings.font, size: 16, weight: .regular, smallText: settings.smallText)
        var textColor = MossTheme.ink

        switch block.kind {
        case .heading1:
            font = MossTheme.pageFont(settings.font, size: 26, weight: .bold, smallText: settings.smallText)
            topPaddingConstraint?.constant = 12
        case .heading2:
            font = MossTheme.pageFont(settings.font, size: 21, weight: .semibold, smallText: settings.smallText)
            topPaddingConstraint?.constant = 10
        case .heading3:
            font = MossTheme.pageFont(settings.font, size: 18, weight: .semibold, smallText: settings.smallText)
            topPaddingConstraint?.constant = 8
        case .bulletedList:
            prefixLabel.isHidden = false
            prefixLabel.text = "•"
            prefixLabel.font = MossTheme.uiFont(size: 18, weight: .bold)
            prefixWidthConstraint?.constant = 18
            textGapConstraint?.constant = 6
        case .numberedList:
            prefixLabel.isHidden = false
            prefixLabel.text = "\(listIndex)."
            prefixLabel.font = MossTheme.uiFont(size: 15, weight: .medium)
            prefixWidthConstraint?.constant = 22
            textGapConstraint?.constant = 6
        case .todo:
            prefixButton.isHidden = false
            prefixButton.setImage(
                MossIcons.phosphor(block.checked ? "check-square" : "square", size: 19),
                for: .normal
            )
            prefixButton.tintColor = block.checked ? MossTheme.accent : MossTheme.secondaryInk
            prefixWidthConstraint?.constant = 22
            textGapConstraint?.constant = 8
            if block.checked {
                textColor = MossTheme.mutedInk
            }
        case .toggle:
            let expanded = block.config["expanded"]?.boolValue ?? false
            prefixButton.isHidden = false
            prefixButton.setImage(
                MossIcons.phosphor(expanded ? "caret-down" : "caret-right", size: 15),
                for: .normal
            )
            prefixButton.tintColor = MossTheme.secondaryInk
            prefixWidthConstraint?.constant = 20
            textGapConstraint?.constant = 6
            if expanded, let body = block.config["body"]?.stringValue, !body.isEmpty {
                toggleBodyLabel.isHidden = false
                toggleBodyLabel.text = body
                toggleBodyLabel.font = MossTheme.pageFont(settings.font, size: 15, smallText: settings.smallText)
            }
        case .quote:
            quoteBar.isHidden = false
            prefixWidthConstraint?.constant = 3
            textGapConstraint?.constant = 12
            textColor = MossTheme.secondaryInk
            topPaddingConstraint?.constant = 5
            bottomPaddingConstraint?.constant = -5
        case .callout:
            cardBg.backgroundColor = MossTheme.surface
            cardBg.layer.borderWidth = 1
            cardBg.layer.borderColor = MossTheme.hairline.cgColor
            prefixLabel.isHidden = false
            prefixLabel.text = block.config["icon"]?.stringValue ?? "💡"
            prefixLabel.font = MossTheme.uiFont(size: 18)
            prefixLeadingConstraint?.constant = 12
            prefixWidthConstraint?.constant = 24
            textGapConstraint?.constant = 10
            textTrailingConstraint?.constant = -14
            textTopConstraint?.constant = 12
            toggleBottomConstraint?.constant = -12
            topPaddingConstraint?.constant = 6
            bottomPaddingConstraint?.constant = -6
        case .code:
            cardBg.backgroundColor = MossTheme.surface
            cardBg.layer.borderWidth = 1
            cardBg.layer.borderColor = MossTheme.hairline.cgColor
            font = MossTheme.monoFont(size: settings.smallText ? 12.5 : 13.5)
            langLabel.isHidden = false
            langLabel.text = (block.config["language"]?.stringValue ?? "plain").uppercased()
            textGapConstraint?.constant = 14
            textTrailingConstraint?.constant = -14
            textTopConstraint?.constant = 24
            toggleBottomConstraint?.constant = -12
            topPaddingConstraint?.constant = 6
            bottomPaddingConstraint?.constant = -6
        default:
            break
        }

        let paraStyle = NSMutableParagraphStyle()
        paraStyle.lineSpacing = block.kind == .code ? 4 : 3.5
        var attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: textColor,
            .paragraphStyle: paraStyle
        ]
        if block.kind == .todo && block.checked {
            attrs[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
            attrs[.strikethroughColor] = MossTheme.mutedInk
        }

        if textView.text != block.text || textView.font != font {
            let sel = textView.selectedRange
            textView.attributedText = NSAttributedString(string: block.text, attributes: attrs)
            if sel.location <= block.text.utf16.count {
                textView.selectedRange = sel
            }
        }
        textView.typingAttributes = attrs
    }

    public func updateToggleState(expanded: Bool, body: String?, settings: PageSettings) {
        UIView.performWithoutAnimation {
            prefixButton.setImage(
                MossIcons.phosphor(expanded ? "caret-down" : "caret-right", size: 15),
                for: .normal
            )
            if expanded, let body, !body.isEmpty {
                toggleBodyLabel.isHidden = false
                toggleBodyLabel.text = body
                toggleBodyLabel.font = MossTheme.pageFont(settings.font, size: 15, smallText: settings.smallText)
            } else {
                toggleBodyLabel.isHidden = true
                toggleBodyLabel.text = nil
            }
            contentView.layoutIfNeeded()
        }
    }

    public func textViewDidBeginEditing(_ textView: UITextView) {
        onBeginEditing?(textView)
    }

    public func textView(
        _ textView: UITextView,
        shouldChangeTextIn range: NSRange,
        replacementText text: String
    ) -> Bool {
        if text == "\n" && currentKind != .code {
            onReturnPressed?()
            return false
        }
        if text == "/" && textView.text.isEmpty {
            onSlashTriggered?()
            return false
        }
        return true
    }

    public func textViewDidChange(_ textView: UITextView) {
        guard !isUpdatingProgrammatically else { return }
        onTextChanged?(textView.text ?? "")
        onHeightChanged?()
    }
}

/// Non-text structural & rich block cell (Divider, ChildPage, SimpleTable, Image, Bookmark,
/// TableOfContents, and native read/preview cards for Equation/Graph/Map/PDF/Video/Audio/File/Embed/SyncedBlock).
public final class BlockWidgetCell: UITableViewCell {
    public static let reuseId = "BlockWidgetCell"

    public var onTapChildPage: ((String) -> Void)?
    public var onTapBookmark: ((String) -> Void)?
    public var onUpdateSimpleTable: (([[String]]) -> Void)?

    private let container = UIView()

    public override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        backgroundColor = .clear
        contentView.backgroundColor = .clear

        container.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(container)
        NSLayoutConstraint.activate([
            container.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 6),
            container.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -6),
            container.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 20),
            container.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -20)
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public func configure(block: Block, headings: [Block], childPages: [Page]) {
        container.subviews.forEach { $0.removeFromSuperview() }
        container.backgroundColor = .clear
        container.layer.borderWidth = 0
        container.layer.cornerRadius = 0

        switch block.kind {
        case .divider:
            let line = UIView()
            line.backgroundColor = MossTheme.hairline
            line.translatesAutoresizingMaskIntoConstraints = false
            container.addSubview(line)
            NSLayoutConstraint.activate([
                line.leadingAnchor.constraint(equalTo: container.leadingAnchor),
                line.trailingAnchor.constraint(equalTo: container.trailingAnchor),
                line.topAnchor.constraint(equalTo: container.topAnchor, constant: 10),
                line.bottomAnchor.constraint(equalTo: container.bottomAnchor, constant: -10),
                line.heightAnchor.constraint(equalToConstant: 1)
            ])

        case .childPage:
            let childId = block.config["child_page_id"]?.stringValue
            let matched = childPages.first(where: { $0.id == childId })
            let btn = UIButton(type: .system)
            btn.translatesAutoresizingMaskIntoConstraints = false
            var cfg = UIButton.Configuration.plain()
            cfg.contentInsets = NSDirectionalEdgeInsets(top: 8, leading: 4, bottom: 8, trailing: 4)
            cfg.baseForegroundColor = MossTheme.ink
            let title = matched?.displayTitle ?? (block.text.isEmpty ? "Untitled" : block.text)
            let prefix = (matched?.icon.isEmpty == false) ? "\(matched!.icon)  " : ""
            if prefix.isEmpty {
                cfg.image = MossIcons.phosphor(matched?.kind == .database ? "table" : "file-text", size: 17)
                cfg.imagePadding = 9
            }
            var attr = AttributedString(prefix + title)
            attr.font = MossTheme.uiFont(size: 16, weight: .medium)
            attr.uiKit.underlineStyle = .single
            cfg.attributedTitle = attr
            btn.configuration = cfg
            btn.contentHorizontalAlignment = .leading
            btn.addAction(UIAction { [weak self] _ in
                if let childId { self?.onTapChildPage?(childId) }
            }, for: .touchUpInside)
            container.addSubview(btn)
            NSLayoutConstraint.activate([
                btn.topAnchor.constraint(equalTo: container.topAnchor),
                btn.bottomAnchor.constraint(equalTo: container.bottomAnchor),
                btn.leadingAnchor.constraint(equalTo: container.leadingAnchor),
                btn.trailingAnchor.constraint(equalTo: container.trailingAnchor)
            ])

        case .simpleTable:
            buildSimpleTable(block: block)

        case .image:
            buildImageCard(block: block)

        case .bookmark:
            buildBookmarkCard(block: block)

        case .tableOfContents:
            buildTableOfContents(headings: headings)

        case .equation:
            buildSpecializedCard(
                icon: "function",
                badge: "Equation",
                title: block.text.isEmpty ? "Empty equation" : block.text,
                subtitle: "Rendered in Geist Mono",
                useMono: true
            )

        default:
            buildSpecializedCard(
                icon: MossIcons.iconName(for: block.kind),
                badge: block.kind.label,
                title: block.text.isEmpty ? "\(block.kind.label) block" : block.text,
                subtitle: "Synced from desktop Moss block",
                useMono: false
            )
        }
    }

    private func buildSimpleTable(block: Block) {
        let rows: [[String]] = block.config["rows"]?.arrayValue?.compactMap { rowVal in
            rowVal.arrayValue?.map { $0.stringValue ?? "" }
        } ?? [["Column 1", "Column 2"], ["", ""]]

        container.backgroundColor = MossTheme.surface
        container.layer.cornerRadius = 10
        container.layer.cornerCurve = .continuous
        container.layer.borderWidth = 1
        container.layer.borderColor = MossTheme.hairline.cgColor
        container.clipsToBounds = true

        let scroll = UIScrollView()
        scroll.translatesAutoresizingMaskIntoConstraints = false
        scroll.showsHorizontalScrollIndicator = false

        let vStack = UIStackView()
        vStack.axis = .vertical
        vStack.spacing = 0
        vStack.translatesAutoresizingMaskIntoConstraints = false

        for (rIdx, row) in rows.enumerated() {
            let hStack = UIStackView()
            hStack.axis = .horizontal
            hStack.distribution = .fillEqually
            if rIdx == 0 {
                hStack.backgroundColor = MossTheme.elevated
            }
            for (cIdx, val) in row.enumerated() {
                let lbl = UILabel()
                lbl.text = val.isEmpty ? " " : val
                lbl.font = MossTheme.uiFont(size: 13.5, weight: rIdx == 0 ? .semibold : .regular)
                lbl.textColor = MossTheme.ink
                lbl.numberOfLines = 2
                let cellBox = UIView()
                cellBox.layer.borderWidth = 0.5
                cellBox.layer.borderColor = MossTheme.hairline.cgColor
                lbl.translatesAutoresizingMaskIntoConstraints = false
                cellBox.addSubview(lbl)
                NSLayoutConstraint.activate([
                    cellBox.widthAnchor.constraint(greaterThanOrEqualToConstant: 112),
                    lbl.topAnchor.constraint(equalTo: cellBox.topAnchor, constant: 8),
                    lbl.bottomAnchor.constraint(equalTo: cellBox.bottomAnchor, constant: -8),
                    lbl.leadingAnchor.constraint(equalTo: cellBox.leadingAnchor, constant: 10),
                    lbl.trailingAnchor.constraint(equalTo: cellBox.trailingAnchor, constant: -10)
                ])
                if cIdx == 0 {
                    cellBox.isUserInteractionEnabled = false
                }
                hStack.addArrangedSubview(cellBox)
            }
            vStack.addArrangedSubview(hStack)
        }

        scroll.addSubview(vStack)
        container.addSubview(scroll)
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: container.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: container.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: container.trailingAnchor),

            vStack.topAnchor.constraint(equalTo: scroll.topAnchor),
            vStack.bottomAnchor.constraint(equalTo: scroll.bottomAnchor),
            vStack.leadingAnchor.constraint(equalTo: scroll.leadingAnchor),
            vStack.trailingAnchor.constraint(equalTo: scroll.trailingAnchor),
            vStack.heightAnchor.constraint(equalTo: scroll.heightAnchor),
            vStack.widthAnchor.constraint(greaterThanOrEqualTo: scroll.widthAnchor)
        ])
    }

    private func buildImageCard(block: Block) {
        container.backgroundColor = MossTheme.surface
        container.layer.cornerRadius = 12
        container.layer.cornerCurve = .continuous
        container.clipsToBounds = true

        if let path = block.config["local_path"]?.stringValue,
           let img = UIImage(contentsOfFile: path)
        {
            let iv = UIImageView(image: img)
            iv.contentMode = .scaleAspectFill
            iv.clipsToBounds = true
            iv.translatesAutoresizingMaskIntoConstraints = false
            container.addSubview(iv)
            NSLayoutConstraint.activate([
                iv.topAnchor.constraint(equalTo: container.topAnchor),
                iv.bottomAnchor.constraint(equalTo: container.bottomAnchor),
                iv.leadingAnchor.constraint(equalTo: container.leadingAnchor),
                iv.trailingAnchor.constraint(equalTo: container.trailingAnchor),
                iv.heightAnchor.constraint(equalToConstant: 210)
            ])
        } else {
            buildSpecializedCard(
                icon: "images-square",
                badge: "Image",
                title: block.text.isEmpty ? "Local image attachment" : block.text,
                subtitle: "Tap + or Image in the keyboard bar to attach a photo",
                useMono: false
            )
        }
    }

    private func buildBookmarkCard(block: Block) {
        let urlStr = block.config["url"]?.stringValue ?? ""
        let desc = block.config["description"]?.stringValue ?? urlStr
        buildSpecializedCard(
            icon: "link",
            badge: "Bookmark",
            title: block.text.isEmpty ? (urlStr.isEmpty ? "Web bookmark" : urlStr) : block.text,
            subtitle: desc,
            useMono: false
        )
        if !urlStr.isEmpty {
            container.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(handleBookmarkTap)))
            container.accessibilityHint = urlStr
        }
    }

    @objc private func handleBookmarkTap() {
        if let hint = container.accessibilityHint {
            onTapBookmark?(hint)
        }
    }

    private func buildTableOfContents(headings: [Block]) {
        container.backgroundColor = MossTheme.surface
        container.layer.cornerRadius = 10
        container.layer.cornerCurve = .continuous
        let stack = UIStackView()
        stack.axis = .vertical
        stack.spacing = 6
        stack.translatesAutoresizingMaskIntoConstraints = false
        let hdr = UILabel()
        hdr.text = "TABLE OF CONTENTS"
        hdr.font = MossTheme.uiFont(size: 11, weight: .semibold)
        hdr.textColor = MossTheme.mutedInk
        stack.addArrangedSubview(hdr)
        if headings.isEmpty {
            let empty = UILabel()
            empty.text = "Add headings to populate the outline."
            empty.font = MossTheme.uiFont(size: 13.5)
            empty.textColor = MossTheme.secondaryInk
            stack.addArrangedSubview(empty)
        } else {
            for h in headings {
                let lbl = UILabel()
                let indent = h.kind == .heading1 ? "" : (h.kind == .heading2 ? "  " : "    ")
                lbl.text = indent + h.text
                lbl.font = MossTheme.uiFont(size: 14, weight: .medium)
                lbl.textColor = MossTheme.secondaryInk
                stack.addArrangedSubview(lbl)
            }
        }
        container.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: container.topAnchor, constant: 12),
            stack.bottomAnchor.constraint(equalTo: container.bottomAnchor, constant: -12),
            stack.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: 14),
            stack.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -14)
        ])
    }

    private func buildSpecializedCard(icon: String, badge: String, title: String, subtitle: String, useMono: Bool) {
        container.backgroundColor = MossTheme.surface
        container.layer.cornerRadius = 12
        container.layer.cornerCurve = .continuous
        container.layer.borderWidth = 1
        container.layer.borderColor = MossTheme.hairline.cgColor

        let iv = UIImageView(image: MossIcons.phosphor(icon, size: 18))
        iv.tintColor = MossTheme.secondaryInk
        iv.translatesAutoresizingMaskIntoConstraints = false

        let badgeLbl = UILabel()
        badgeLbl.text = badge.uppercased()
        badgeLbl.font = MossTheme.uiFont(size: 10.5, weight: .semibold)
        badgeLbl.textColor = MossTheme.mutedInk

        let titleLbl = UILabel()
        titleLbl.text = title
        titleLbl.font = useMono ? MossTheme.monoFont(size: 14, weight: .medium) : MossTheme.uiFont(size: 15, weight: .medium)
        titleLbl.textColor = MossTheme.ink
        titleLbl.numberOfLines = 3

        let subLbl = UILabel()
        subLbl.text = subtitle
        subLbl.font = MossTheme.uiFont(size: 12.5)
        subLbl.textColor = MossTheme.secondaryInk
        subLbl.numberOfLines = 2

        let textStack = UIStackView(arrangedSubviews: [badgeLbl, titleLbl, subLbl])
        textStack.axis = .vertical
        textStack.spacing = 3
        textStack.translatesAutoresizingMaskIntoConstraints = false

        container.addSubview(iv)
        container.addSubview(textStack)
        NSLayoutConstraint.activate([
            iv.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: 14),
            iv.topAnchor.constraint(equalTo: container.topAnchor, constant: 14),
            iv.widthAnchor.constraint(equalToConstant: 20),
            iv.heightAnchor.constraint(equalToConstant: 20),

            textStack.leadingAnchor.constraint(equalTo: iv.trailingAnchor, constant: 12),
            textStack.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -14),
            textStack.topAnchor.constraint(equalTo: container.topAnchor, constant: 12),
            textStack.bottomAnchor.constraint(equalTo: container.bottomAnchor, constant: -12)
        ])
    }
}
