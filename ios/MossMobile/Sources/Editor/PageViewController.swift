import PhotosUI
import UIKit

/// Document Page controller with scroll-driven sticky header, cover banner, emoji icon,
/// editable H1 title, virtualized TextKit 2 block editor, drag-to-reorder, slash menu,
/// keyboard accessory bar, comments sheet, and Page `•••` Actions sheet.
public final class PageViewController: UIViewController {
    private let coordinator: MossAppCoordinator
    private var payload: OpenPagePayload
    private var page: Page
    private var blocks: [Block]
    private var isFavorite: Bool
    private var isLocked: Bool
    private let focusTitleOnAppear: Bool

    private let topBar = MossPageTopBar()
    private let tableView = UITableView(frame: .zero, style: .plain)
    private let accessoryBar = EditorAccessoryBar()

    // Header subviews
    private let headerContainer = UIView()
    private let coverAnchorView = UIView()
    private var coverAnchorHeightConstraint: NSLayoutConstraint?
    private let coverView = CoverBannerView()
    private let iconButton = UIButton(type: .system)
    private var iconTopConstraint: NSLayoutConstraint?
    private var titleTopToIconConstraint: NSLayoutConstraint?
    private var titleTopToCoverConstraint: NSLayoutConstraint?
    private let titleTextView = UITextView()
    private let titlePlaceholder = UILabel()

    private var activeBlockIndex: Int = 0
    private var saveTimer: Timer?
    private var lastScrollY: CGFloat = 0

    public init(coordinator: MossAppCoordinator, payload: OpenPagePayload, focusTitleOnAppear: Bool = false) {
        self.coordinator = coordinator
        self.payload = payload
        self.page = payload.page
        self.blocks = payload.blocks.isEmpty
            ? [Block(pageId: payload.page.id, kind: .paragraph, text: "", sortOrder: 0)]
            : payload.blocks
        self.isFavorite = payload.isFavorite
        self.isLocked = payload.isLocked
        self.focusTitleOnAppear = focusTitleOnAppear
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.canvas
        additionalSafeAreaInsets.top = 64
        setupTable()
        setupTopBar()
        setupHeader()
        wireAccessoryBar()
        applyPageAppearance()
    }

    public override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if focusTitleOnAppear && page.title.isEmpty {
            titleTextView.becomeFirstResponder()
        }
        let args = ProcessInfo.processInfo.arguments
        if let idx = args.firstIndex(of: "-mossScroll"), idx + 1 < args.count, let offset = Double(args[idx + 1]) {
            tableView.setContentOffset(CGPoint(x: 0, y: offset), animated: false)
        }
    }

    public override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        resizeTableHeaderIfNeeded()
        updateCoverTopBleed()
    }

    private func setupTopBar() {
        topBar.translatesAutoresizingMaskIntoConstraints = false
        let parentSub = payload.breadcrumb.last?.title ?? "Private"
        topBar.configure(title: page.displayTitle, subtitle: parentSub, icon: page.icon)
        topBar.onBack = { [weak self] in
            self?.flushSave()
            self?.navigationController?.popViewController(animated: true)
        }
        topBar.onMore = { [weak self] in self?.presentPageActions() }

        view.addSubview(topBar)
        NSLayoutConstraint.activate([
            topBar.topAnchor.constraint(equalTo: view.topAnchor),
            topBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            topBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            topBar.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor)
        ])
        topBar.attach(to: tableView)
    }

    private func setupTable() {
        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = MossTheme.canvas
        tableView.separatorStyle = .none
        tableView.keyboardDismissMode = .interactive
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 44
        tableView.contentInset = UIEdgeInsets(top: 0, left: 0, bottom: 140, right: 0)
        tableView.scrollIndicatorInsets = tableView.contentInset
        tableView.dataSource = self
        tableView.delegate = self
        tableView.dragDelegate = self
        tableView.dropDelegate = self
        tableView.dragInteractionEnabled = true
        tableView.register(BlockTextCell.self, forCellReuseIdentifier: BlockTextCell.reuseId)
        tableView.register(BlockWidgetCell.self, forCellReuseIdentifier: BlockWidgetCell.reuseId)

        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            tableView.topAnchor.constraint(equalTo: view.topAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    private func setupHeader() {
        headerContainer.backgroundColor = .clear
        headerContainer.clipsToBounds = false

        coverAnchorView.translatesAutoresizingMaskIntoConstraints = false
        coverAnchorView.backgroundColor = .clear
        coverAnchorView.isUserInteractionEnabled = false
        headerContainer.addSubview(coverAnchorView)

        // Placed directly in tableView so negative-y top bleed is never clipped by tableHeaderView
        // while still participating in tableView's scroll and topEdgeEffect progressive blur.
        coverView.clipsToBounds = true
        coverView.isUserInteractionEnabled = false
        tableView.insertSubview(coverView, at: 0)

        iconButton.translatesAutoresizingMaskIntoConstraints = false
        iconButton.titleLabel?.font = MossTheme.uiFont(size: 46)
        iconButton.contentHorizontalAlignment = .leading
        iconButton.addAction(UIAction { [weak self] _ in self?.presentEmojiPicker() }, for: .touchUpInside)
        headerContainer.addSubview(iconButton)

        titleTextView.translatesAutoresizingMaskIntoConstraints = false
        titleTextView.backgroundColor = .clear
        titleTextView.isScrollEnabled = false
        titleTextView.textContainerInset = .zero
        titleTextView.textContainer.lineFragmentPadding = 0
        titleTextView.textColor = MossTheme.ink
        titleTextView.delegate = self
        titleTextView.inputAccessoryView = accessoryBar
        headerContainer.addSubview(titleTextView)

        titlePlaceholder.translatesAutoresizingMaskIntoConstraints = false
        titlePlaceholder.text = "New page"
        titlePlaceholder.textColor = MossTheme.mutedInk
        titlePlaceholder.isUserInteractionEnabled = false
        headerContainer.addSubview(titlePlaceholder)

        let covH = coverAnchorView.heightAnchor.constraint(equalToConstant: 0)
        coverAnchorHeightConstraint = covH

        let iconTop = iconButton.topAnchor.constraint(equalTo: coverAnchorView.bottomAnchor, constant: 10)
        iconTopConstraint = iconTop

        let titleToIcon = titleTextView.topAnchor.constraint(equalTo: iconButton.bottomAnchor, constant: 6)
        titleTopToIconConstraint = titleToIcon

        let titleToCover = titleTextView.topAnchor.constraint(equalTo: coverAnchorView.bottomAnchor, constant: 4)
        titleTopToCoverConstraint = titleToCover

        NSLayoutConstraint.activate([
            coverAnchorView.topAnchor.constraint(equalTo: headerContainer.topAnchor),
            coverAnchorView.leadingAnchor.constraint(equalTo: headerContainer.leadingAnchor),
            coverAnchorView.trailingAnchor.constraint(equalTo: headerContainer.trailingAnchor),
            covH,

            iconTop,
            iconButton.leadingAnchor.constraint(equalTo: headerContainer.leadingAnchor, constant: 20),

            titleTextView.leadingAnchor.constraint(equalTo: headerContainer.leadingAnchor, constant: 20),
            titleTextView.trailingAnchor.constraint(equalTo: headerContainer.trailingAnchor, constant: -20),
            titleTextView.bottomAnchor.constraint(equalTo: headerContainer.bottomAnchor, constant: -14),

            titlePlaceholder.leadingAnchor.constraint(equalTo: titleTextView.leadingAnchor),
            titlePlaceholder.topAnchor.constraint(equalTo: titleTextView.topAnchor)
        ])

        tableView.tableHeaderView = headerContainer
    }

    private func applyPageAppearance() {
        let titleFont = MossTheme.pageFont(page.settings.font, size: 32, weight: .bold, smallText: page.settings.smallText)
        titleTextView.font = titleFont
        titleTextView.text = page.title
        titleTextView.isEditable = !isLocked
        titlePlaceholder.font = titleFont
        titlePlaceholder.isHidden = !page.title.isEmpty

        let hasIcon = !page.icon.isEmpty
        let hasCover = page.cover != nil

        if hasIcon {
            iconButton.isHidden = false
            iconButton.setTitle(page.icon, for: .normal)
            iconTopConstraint?.constant = hasCover ? 10 : 4
            titleTopToCoverConstraint?.isActive = false
            titleTopToIconConstraint?.isActive = true
        } else {
            iconButton.setTitle(nil, for: .normal)
            iconButton.isHidden = true
            titleTopToIconConstraint?.isActive = false
            titleTopToCoverConstraint?.constant = hasCover ? 16 : 4
            titleTopToCoverConstraint?.isActive = true
        }

        if let cover = page.cover {
            coverAnchorHeightConstraint?.constant = 136
            coverView.isHidden = false
            let start = UIColor(hexString: cover.start ?? cover.color ?? "#334155") ?? UIColor(hex: 0x334155)
            let end = UIColor(hexString: cover.end ?? cover.color ?? "#0F172A") ?? UIColor(hex: 0x0F172A)
            coverView.setGradient(start: start, end: end)
        } else {
            coverAnchorHeightConstraint?.constant = 0
            coverView.isHidden = true
        }

        topBar.configure(title: page.displayTitle, subtitle: payload.breadcrumb.last?.title ?? "Private", icon: page.icon)
        resizeTableHeaderIfNeeded()
        updateCoverTopBleed()
        tableView.reloadData()
    }

    private func updateCoverTopBleed() {
        guard page.cover != nil else { return }
        let width = tableView.bounds.width
        guard width > 0 else { return }
        let topInset = max(tableView.adjustedContentInset.top, view.safeAreaInsets.top)
        let coverBottomY: CGFloat = 136
        let coverTopY = min(-topInset, tableView.contentOffset.y)
        let targetFrame = CGRect(
            x: 0,
            y: coverTopY,
            width: width,
            height: max(0, coverBottomY - coverTopY)
        )
        if coverView.frame != targetFrame {
            coverView.frame = targetFrame
        }
    }

    private func resizeTableHeaderIfNeeded() {
        let width = tableView.bounds.width
        guard width > 0 else { return }
        let target = headerContainer.systemLayoutSizeFitting(
            CGSize(width: width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        )
        if abs(headerContainer.frame.height - target.height) > 0.5 || abs(headerContainer.frame.width - width) > 0.5 {
            headerContainer.frame = CGRect(x: 0, y: 0, width: width, height: target.height)
            tableView.tableHeaderView = headerContainer
        }
    }

    private func wireAccessoryBar() {
        accessoryBar.onInsertBlock = { [weak self] in self?.presentBlockPicker(turnInto: false) }
        accessoryBar.onTurnInto = { [weak self] in self?.presentBlockPicker(turnInto: true) }
        accessoryBar.onPickEmoji = { [weak self] in self?.presentEmojiPicker() }
        accessoryBar.onInsertImage = { [weak self] in self?.presentPhotoPicker() }
        accessoryBar.onInsertMention = { [weak self] in self?.presentLinkPagePicker() }
        accessoryBar.onIndent = { [weak self] in self?.adjustActiveBlockDepth(delta: 1) }
        accessoryBar.onOutdent = { [weak self] in self?.adjustActiveBlockDepth(delta: -1) }
        accessoryBar.onDismissKeyboard = { [weak self] in self?.view.endEditing(true) }
    }

    private func presentBlockPicker(turnInto: Bool) {
        let picker = BlockPickerSheetViewController(title: turnInto ? "Turn into" : "Insert block")
        picker.onSelect = { [weak self] kind in
            guard let self else { return }
            if turnInto, self.blocks.indices.contains(self.activeBlockIndex) {
                self.blocks[self.activeBlockIndex].kind = kind
                self.scheduleSave()
                self.tableView.reloadData()
            } else {
                self.insertBlock(kind: kind, after: self.activeBlockIndex)
            }
        }
        if let sheet = picker.sheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
        }
        present(picker, animated: true)
    }

    private func insertBlock(kind: BlockKind, after index: Int) {
        let insertAt = min(blocks.count, max(0, index + 1))
        var block = Block(pageId: page.id, kind: kind, text: "", sortOrder: insertAt)
        if kind == .childPage {
            if let sub = try? coordinator.bridge.createPage(
                workspaceId: page.workspaceId,
                parentId: page.id,
                title: "Untitled",
                icon: "📄",
                kind: .document
            ) {
                block.text = sub.displayTitle
                block.config = .object(["child_page_id": .string(sub.id)])
                payload = (try? coordinator.bridge.openPage(pageId: page.id, recordVisit: false)) ?? payload
            }
        } else if kind == .simpleTable {
            block.config = .object([
                "header_row": .bool(true),
                "rows": .array([
                    .array([.string("Column 1"), .string("Column 2"), .string("Column 3")]),
                    .array([.string("Item 1"), .string(""), .string("")])
                ])
            ])
        } else if kind == .callout {
            block.config = .object(["icon": .string("💡")])
        } else if kind == .code {
            block.config = .object(["language": .string("swift")])
        } else if kind == .toggle {
            block.config = .object(["expanded": .bool(true), "body": .string("Toggle details…")])
        }

        blocks.insert(block, at: insertAt)
        activeBlockIndex = insertAt
        scheduleSave()
        tableView.reloadData()
        focusBlock(at: insertAt)
    }

    private func focusBlock(at index: Int) {
        guard blocks.indices.contains(index) else { return }
        let ip = IndexPath(row: index, section: 0)
        tableView.scrollToRow(at: ip, at: .none, animated: true)
        DispatchQueue.main.async { [weak self] in
            if let cell = self?.tableView.cellForRow(at: ip) as? BlockTextCell {
                cell.textView.becomeFirstResponder()
            }
        }
    }

    private func adjustActiveBlockDepth(delta: Int) {
        guard blocks.indices.contains(activeBlockIndex) else { return }
        blocks[activeBlockIndex].depth = max(0, min(5, blocks[activeBlockIndex].depth + delta))
        scheduleSave()
        tableView.reloadRows(at: [IndexPath(row: activeBlockIndex, section: 0)], with: .none)
    }

    private func presentEmojiPicker() {
        let emojis = ["📄", "⚡", "✳️", "🎁", "🕹️", "📐", "🚀", "🌿", "🔥", "🎯", "📚", "🧠", "🛠️", "🌍", "✨", "Remove icon"]
        let sheet = UIAlertController(title: "Choose page icon", message: nil, preferredStyle: .actionSheet)
        for e in emojis.prefix(10) {
            sheet.addAction(UIAlertAction(title: e, style: .default) { [weak self] _ in
                guard let self else { return }
                let val = e == "Remove icon" ? "" : e
                if let updated = try? self.coordinator.bridge.updatePage(pageId: self.page.id, icon: val) {
                    self.page = updated
                    self.applyPageAppearance()
                    self.coordinator.notifyDataChanged()
                }
            })
        }
        sheet.addAction(UIAlertAction(title: "Remove icon", style: .destructive) { [weak self] _ in
            guard let self else { return }
            if let updated = try? self.coordinator.bridge.updatePage(pageId: self.page.id, icon: "") {
                self.page = updated
                self.applyPageAppearance()
                self.coordinator.notifyDataChanged()
            }
        })
        sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        present(sheet, animated: true)
    }

    private func presentPhotoPicker() {
        var config = PHPickerConfiguration()
        config.filter = .images
        config.selectionLimit = 1
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = self
        present(picker, animated: true)
    }

    private func presentLinkPagePicker() {
        guard let snap = try? coordinator.bridge.homeSnapshot(workspaceId: page.workspaceId) else { return }
        let candidates = snap.recents.map(\.page)
        let sheet = UIAlertController(title: "Link page", message: nil, preferredStyle: .actionSheet)
        for p in candidates.prefix(8) {
            sheet.addAction(UIAlertAction(title: "\(p.icon) \(p.displayTitle)", style: .default) { [weak self] _ in
                guard let self else { return }
                let block = Block(
                    pageId: self.page.id,
                    kind: .childPage,
                    text: p.displayTitle,
                    sortOrder: self.blocks.count,
                    config: .object(["child_page_id": .string(p.id)])
                )
                self.blocks.append(block)
                self.scheduleSave()
                self.tableView.reloadData()
            })
        }
        sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        present(sheet, animated: true)
    }

    private func presentPageActions() {
        MossHaptics.tap()
        flushSave()
        let words = blocks.reduce(0) { $0 + $1.text.split(whereSeparator: \.isWhitespace).count }
        let bc = payload.breadcrumb.map(\.title).joined(separator: " / ")
        let sheetVC = PageActionsSheetViewController(
            page: page,
            breadcrumbText: bc,
            isFavorite: isFavorite,
            isLocked: isLocked,
            wordCount: words,
            commentCount: payload.commentCount
        )
        sheetVC.onFontChanged = { [weak self] font in
            guard let self else { return }
            if let updated = try? self.coordinator.bridge.updatePage(pageId: self.page.id, font: font) {
                self.page = updated
                self.applyPageAppearance()
            }
        }
        sheetVC.onSmallTextChanged = { [weak self] small in
            guard let self else { return }
            if let updated = try? self.coordinator.bridge.updatePage(pageId: self.page.id, smallText: small) {
                self.page = updated
                self.applyPageAppearance()
            }
        }
        sheetVC.onToggleFavorite = { [weak self] in
            guard let self else { return }
            self.isFavorite = (try? self.coordinator.bridge.toggleFavorite(workspaceId: self.page.workspaceId, pageId: self.page.id)) ?? self.isFavorite
            self.coordinator.notifyDataChanged()
        }
        sheetVC.onShare = { [weak self] in self?.exportMarkdown() }
        sheetVC.onCopyContents = { [weak self] in
            guard let self else { return }
            UIPasteboard.general.string = self.buildMarkdownString()
            MossHaptics.success()
        }
        sheetVC.onDuplicate = { [weak self] in
            guard let self else { return }
            if let copy = try? self.coordinator.bridge.duplicatePage(pageId: self.page.id) {
                self.coordinator.notifyDataChanged()
                self.coordinator.openPage(pageId: copy.id)
            }
        }
        sheetVC.onMoveToTrash = { [weak self] in
            guard let self else { return }
            try? self.coordinator.bridge.deletePage(pageId: self.page.id)
            self.coordinator.notifyDataChanged()
            self.navigationController?.popViewController(animated: true)
        }
        sheetVC.onPickIcon = { [weak self] in self?.presentEmojiPicker() }
        sheetVC.onToggleCover = { [weak self] in
            guard let self else { return }
            let clear = self.page.cover != nil
            let coverDict: [String: Any]? = clear ? nil : ["kind": "gradient", "start": "#2563EB", "end": "#0F172A"]
            if let updated = try? self.coordinator.bridge.updatePage(pageId: self.page.id, cover: coverDict, clearCover: clear) {
                self.page = updated
                self.applyPageAppearance()
            }
        }
        sheetVC.onOpenComments = { [weak self] in
            guard let self else { return }
            let vc = CommentsSheetViewController(coordinator: self.coordinator, workspaceId: self.page.workspaceId, pageId: self.page.id)
            if let sheet = vc.sheetPresentationController {
                sheet.detents = [.medium(), .large()]
                sheet.prefersGrabberVisible = true
            }
            self.present(vc, animated: true)
        }
        sheetVC.onToggleLock = { [weak self] in
            guard let self else { return }
            self.isLocked = (try? self.coordinator.bridge.toggleLockPage(pageId: self.page.id)) ?? self.isLocked
            self.applyPageAppearance()
        }
        sheetVC.onExportMarkdown = { [weak self] in self?.exportMarkdown() }

        if let sheet = sheetVC.sheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
            sheet.preferredCornerRadius = 24
        }
        present(sheetVC, animated: true)
    }

    private func buildMarkdownString() -> String {
        var lines = ["# \(page.displayTitle)", ""]
        for b in blocks {
            switch b.kind {
            case .heading1: lines.append("# \(b.text)")
            case .heading2: lines.append("## \(b.text)")
            case .heading3: lines.append("### \(b.text)")
            case .bulletedList: lines.append("- \(b.text)")
            case .numberedList: lines.append("1. \(b.text)")
            case .todo: lines.append("- [\(b.checked ? "x" : " ")] \(b.text)")
            case .quote: lines.append("> \(b.text)")
            case .code: lines.append("```\n\(b.text)\n```")
            case .divider: lines.append("---")
            default: lines.append(b.text)
            }
        }
        return lines.joined(separator: "\n")
    }

    private func exportMarkdown() {
        let md = buildMarkdownString()
        let vc = UIActivityViewController(activityItems: [md], applicationActivities: nil)
        present(vc, animated: true)
    }

    private func scheduleSave() {
        saveTimer?.invalidate()
        saveTimer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: false) { [weak self] _ in
            self?.flushSave()
        }
    }

    private func flushSave() {
        saveTimer?.invalidate()
        saveTimer = nil
        _ = try? coordinator.bridge.saveBlocks(pageId: page.id, blocks: blocks)
    }

    private func isWidgetKind(_ kind: BlockKind) -> Bool {
        switch kind {
        case .paragraph, .heading1, .heading2, .heading3, .bulletedList, .numberedList, .todo, .toggle, .quote, .callout, .code:
            return false
        default:
            return true
        }
    }
}

extension PageViewController: UITextViewDelegate {
    public func textViewDidChange(_ textView: UITextView) {
        guard textView === titleTextView else { return }
        page.title = textView.text ?? ""
        titlePlaceholder.isHidden = !page.title.isEmpty
        topBar.configure(title: page.displayTitle, subtitle: payload.breadcrumb.last?.title ?? "Private", icon: page.icon)
        resizeTableHeaderIfNeeded()
        _ = try? coordinator.bridge.updatePage(pageId: page.id, title: page.title)
        coordinator.notifyDataChanged()
    }

    public func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
        if textView === titleTextView && text == "\n" {
            focusBlock(at: 0)
            return false
        }
        return true
    }
}

extension PageViewController: UITableViewDataSource, UITableViewDelegate {
    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        blocks.count
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let block = blocks[indexPath.row]
        if isWidgetKind(block.kind) {
            guard let cell = tableView.dequeueReusableCell(withIdentifier: BlockWidgetCell.reuseId, for: indexPath) as? BlockWidgetCell else {
                return UITableViewCell()
            }
            let headings = blocks.filter { $0.kind == .heading1 || $0.kind == .heading2 || $0.kind == .heading3 }
            cell.configure(block: block, headings: headings, childPages: payload.childPages)
            cell.onTapChildPage = { [weak self] cid in
                self?.coordinator.openPage(pageId: cid)
            }
            cell.onTapBookmark = { urlStr in
                if let url = URL(string: urlStr) { UIApplication.shared.open(url) }
            }
            return cell
        }

        guard let cell = tableView.dequeueReusableCell(withIdentifier: BlockTextCell.reuseId, for: indexPath) as? BlockTextCell else {
            return UITableViewCell()
        }
        var listIndex = 1
        if block.kind == .numberedList {
            var i = indexPath.row - 1
            while i >= 0 && blocks[i].kind == .numberedList && blocks[i].depth == block.depth {
                listIndex += 1
                i -= 1
            }
        }
        cell.configure(
            block: block,
            listIndex: listIndex,
            settings: page.settings,
            isLocked: isLocked,
            accessoryBar: accessoryBar
        )
        let blockId = block.id
        cell.onBeginEditing = { [weak self] _ in
            if let idx = self?.blocks.firstIndex(where: { $0.id == blockId }) {
                self?.activeBlockIndex = idx
            }
        }
        cell.onTextChanged = { [weak self] newText in
            guard let self, let idx = self.blocks.firstIndex(where: { $0.id == blockId }) else { return }
            self.blocks[idx].text = newText
            self.scheduleSave()
        }
        cell.onHeightChanged = { [weak self] in
            UIView.performWithoutAnimation {
                self?.tableView.beginUpdates()
                self?.tableView.endUpdates()
            }
        }
        cell.onReturnPressed = { [weak self] in
            guard let self, let idx = self.blocks.firstIndex(where: { $0.id == blockId }) else { return }
            let nextKind: BlockKind = switch self.blocks[idx].kind {
            case .bulletedList, .numberedList, .todo: self.blocks[idx].kind
            default: .paragraph
            }
            self.insertBlock(kind: nextKind, after: idx)
        }
        cell.onBackspaceEmpty = { [weak self] in
            guard let self, let idx = self.blocks.firstIndex(where: { $0.id == blockId }) else { return }
            if self.blocks[idx].kind != .paragraph {
                self.blocks[idx].kind = .paragraph
                self.scheduleSave()
                self.tableView.reloadRows(at: [IndexPath(row: idx, section: 0)], with: .none)
            } else if self.blocks.count > 1 && idx > 0 {
                self.blocks.remove(at: idx)
                self.scheduleSave()
                self.tableView.deleteRows(at: [IndexPath(row: idx, section: 0)], with: .automatic)
                self.focusBlock(at: idx - 1)
            }
        }
        cell.onSlashTriggered = { [weak self] in
            guard let self, let idx = self.blocks.firstIndex(where: { $0.id == blockId }) else { return }
            self.activeBlockIndex = idx
            self.presentBlockPicker(turnInto: true)
        }
        cell.onToggleTodo = { [weak self] in
            guard let self, let idx = self.blocks.firstIndex(where: { $0.id == blockId }) else { return }
            self.blocks[idx].checked.toggle()
            try? self.coordinator.bridge.setTodoChecked(pageId: self.page.id, blockId: blockId, checked: self.blocks[idx].checked)
            self.tableView.reloadRows(at: [IndexPath(row: idx, section: 0)], with: .none)
        }
        cell.onToggleExpand = { [weak self, weak cell] in
            guard let self, let idx = self.blocks.firstIndex(where: { $0.id == blockId }) else { return }
            var dict = self.blocks[idx].config.objectValue ?? [:]
            let expanded = !(dict["expanded"]?.boolValue ?? false)
            dict["expanded"] = .bool(expanded)
            self.blocks[idx].config = .object(dict)
            self.scheduleSave()
            let body = dict["body"]?.stringValue
            cell?.updateToggleState(expanded: expanded, body: body, settings: self.page.settings)
            UIView.performWithoutAnimation {
                self.tableView.beginUpdates()
                self.tableView.endUpdates()
            }
        }
        return cell
    }

    public func scrollViewDidScroll(_ scrollView: UIScrollView) {
        updateCoverTopBleed()
        let y = scrollView.contentOffset.y + scrollView.adjustedContentInset.top
        let threshold: CGFloat = if page.cover != nil {
            page.icon.isEmpty ? 150 : 196
        } else {
            page.icon.isEmpty ? 28 : 68
        }
        let progress = (y - threshold) / 36.0
        topBar.setScrollProgress(progress)

        let delta = y - lastScrollY
        lastScrollY = y
        if y < 20 {
            coordinator.navigationController.setBottomBarHiddenForScroll(false)
        } else if delta > 14 {
            coordinator.navigationController.setBottomBarHiddenForScroll(true)
        } else if delta < -10 {
            coordinator.navigationController.setBottomBarHiddenForScroll(false)
        }
    }
}

extension PageViewController: UITableViewDragDelegate, UITableViewDropDelegate {
    public func tableView(_ tableView: UITableView, itemsForBeginning session: UIDragSession, at indexPath: IndexPath) -> [UIDragItem] {
        guard !isLocked else { return [] }
        MossHaptics.lift()
        let item = UIDragItem(itemProvider: NSItemProvider(object: blocks[indexPath.row].id as NSString))
        item.localObject = blocks[indexPath.row]
        return [item]
    }

    public func tableView(_ tableView: UITableView, dropSessionDidUpdate session: UIDropSession, withDestinationIndexPath destinationIndexPath: IndexPath?) -> UITableViewDropProposal {
        UITableViewDropProposal(operation: .move, intent: .insertAtDestinationIndexPath)
    }

    public func tableView(_ tableView: UITableView, performDropWith coordinator: UITableViewDropCoordinator) {
        guard let item = coordinator.items.first,
              let src = item.sourceIndexPath,
              let dst = coordinator.destinationIndexPath else { return }
        let moved = blocks.remove(at: src.row)
        blocks.insert(moved, at: min(dst.row, blocks.count))
        tableView.moveRow(at: src, to: dst)
        MossHaptics.tick()
        scheduleSave()
    }
}

extension PageViewController: PHPickerViewControllerDelegate {
    public func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        guard let provider = results.first?.itemProvider, provider.canLoadObject(ofClass: UIImage.self) else { return }
        provider.loadObject(ofClass: UIImage.self) { [weak self] obj, _ in
            guard let image = obj as? UIImage, let data = image.jpegData(compressionQuality: 0.85) else { return }
            let dir = MossBridge.shared.dataDirectory.appendingPathComponent("attachments", isDirectory: true)
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let file = dir.appendingPathComponent("\(UUID().uuidString).jpg")
            try? data.write(to: file)
            DispatchQueue.main.async {
                guard let self else { return }
                let block = Block(
                    pageId: self.page.id,
                    kind: .image,
                    text: "",
                    sortOrder: self.blocks.count,
                    config: .object(["local_path": .string(file.path)])
                )
                self.blocks.insert(block, at: min(self.blocks.count, self.activeBlockIndex + 1))
                self.scheduleSave()
                self.tableView.reloadData()
            }
        }
    }
}

private final class CoverBannerView: UIView {
    override class var layerClass: AnyClass { CAGradientLayer.self }

    private var gradientLayer: CAGradientLayer {
        layer as! CAGradientLayer
    }

    func setGradient(start: UIColor, end: UIColor) {
        gradientLayer.colors = [start.cgColor, end.cgColor]
        gradientLayer.startPoint = CGPoint(x: 0, y: 0)
        gradientLayer.endPoint = CGPoint(x: 1, y: 1)
    }
}
