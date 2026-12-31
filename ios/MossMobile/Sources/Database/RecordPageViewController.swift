import UIKit

/// Record Page editor matching `01:33–01:43` (`New page` and `Running Shoes`):
/// - Sticky `< Running Shoes / Wishlist` header
/// - Large editable Title
/// - Stacked editable Property rows for all 21 PropertyKinds + collapsible `⌄ N more properties`
/// - Local comment row + full interactive TextKit 2 block editor body with keyboard accessory bar
public final class RecordPageViewController: UIViewController {
    private let coordinator: MossAppCoordinator
    private var payload: OpenPagePayload
    private var page: Page
    private var database: Database
    private var record: MobileRecordRow
    private var blocks: [Block]
    private var isFavorite: Bool
    private var isLocked: Bool
    private let focusTitleOnAppear: Bool
    private var showAllProperties = false

    private let topBar = MossPageTopBar()
    private let tableView = UITableView(frame: .zero, style: .plain)
    private let accessoryBar = EditorAccessoryBar()

    private let headerContainer = UIView()
    private let titleField = UITextView()
    private let titlePlaceholder = UILabel()
    private let propsStack = UIStackView()
    private let morePropsBtn = UIButton(type: .system)
    private let commentBtn = UIButton(type: .system)

    private var activeBlockIndex = 0
    private var saveTimer: Timer?
    private var lastScrollY: CGFloat = 0

    public init(coordinator: MossAppCoordinator, payload: OpenPagePayload, focusTitleOnAppear: Bool = false) {
        self.coordinator = coordinator
        self.payload = payload
        self.page = payload.page
        guard let ctx = payload.recordContext else {
            fatalError("RecordPageViewController requires recordContext")
        }
        self.database = ctx.database
        self.record = ctx.record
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
        rebuildPropertyRows()
    }

    public override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if focusTitleOnAppear && record.title.isEmpty {
            titleField.becomeFirstResponder()
        }
    }

    public override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        resizeHeaderIfNeeded()
    }

    private func setupTopBar() {
        topBar.translatesAutoresizingMaskIntoConstraints = false
        topBar.configure(title: record.displayTitle, subtitle: database.name, icon: page.icon)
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
        tableView.contentInset = UIEdgeInsets(top: 4, left: 0, bottom: 136, right: 0)
        tableView.dataSource = self
        tableView.delegate = self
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

        let titleFont = MossTheme.pageFont(page.settings.font, size: 30, weight: .bold, smallText: page.settings.smallText)
        titleField.translatesAutoresizingMaskIntoConstraints = false
        titleField.backgroundColor = .clear
        titleField.isScrollEnabled = false
        titleField.textContainerInset = .zero
        titleField.textContainer.lineFragmentPadding = 0
        titleField.font = titleFont
        titleField.textColor = MossTheme.ink
        titleField.text = record.title
        titleField.delegate = self
        titleField.inputAccessoryView = accessoryBar

        titlePlaceholder.translatesAutoresizingMaskIntoConstraints = false
        titlePlaceholder.text = "New page"
        titlePlaceholder.font = titleFont
        titlePlaceholder.textColor = MossTheme.mutedInk
        titlePlaceholder.isHidden = !record.title.isEmpty

        propsStack.axis = .vertical
        propsStack.spacing = 2
        propsStack.translatesAutoresizingMaskIntoConstraints = false

        morePropsBtn.translatesAutoresizingMaskIntoConstraints = false
        morePropsBtn.contentHorizontalAlignment = .leading
        morePropsBtn.addAction(UIAction { [weak self] _ in
            MossHaptics.tick()
            self?.showAllProperties.toggle()
            self?.rebuildPropertyRows()
        }, for: .touchUpInside)

        let div1 = UIView()
        div1.translatesAutoresizingMaskIntoConstraints = false
        div1.backgroundColor = MossTheme.hairline

        var cCfg = UIButton.Configuration.plain()
        cCfg.image = MossIcons.phosphor("user", size: 17)
        cCfg.imagePadding = 10
        cCfg.baseForegroundColor = MossTheme.mutedInk
        cCfg.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 0, bottom: 10, trailing: 0)
        var cAttr = AttributedString(payload.commentCount > 0 ? "\(payload.commentCount) comments · Add a comment…" : "Add a comment…")
        cAttr.font = MossTheme.uiFont(size: 14.5)
        cCfg.attributedTitle = cAttr
        commentBtn.configuration = cCfg
        commentBtn.contentHorizontalAlignment = .leading
        commentBtn.translatesAutoresizingMaskIntoConstraints = false
        commentBtn.addAction(UIAction { [weak self] _ in self?.presentComments() }, for: .touchUpInside)

        let div2 = UIView()
        div2.translatesAutoresizingMaskIntoConstraints = false
        div2.backgroundColor = MossTheme.hairline

        headerContainer.addSubview(titleField)
        headerContainer.addSubview(titlePlaceholder)
        headerContainer.addSubview(propsStack)
        headerContainer.addSubview(morePropsBtn)
        headerContainer.addSubview(div1)
        headerContainer.addSubview(commentBtn)
        headerContainer.addSubview(div2)

        NSLayoutConstraint.activate([
            titleField.topAnchor.constraint(equalTo: headerContainer.topAnchor, constant: 8),
            titleField.leadingAnchor.constraint(equalTo: headerContainer.leadingAnchor, constant: 20),
            titleField.trailingAnchor.constraint(equalTo: headerContainer.trailingAnchor, constant: -20),

            titlePlaceholder.leadingAnchor.constraint(equalTo: titleField.leadingAnchor),
            titlePlaceholder.topAnchor.constraint(equalTo: titleField.topAnchor),

            propsStack.topAnchor.constraint(equalTo: titleField.bottomAnchor, constant: 14),
            propsStack.leadingAnchor.constraint(equalTo: headerContainer.leadingAnchor, constant: 20),
            propsStack.trailingAnchor.constraint(equalTo: headerContainer.trailingAnchor, constant: -20),

            morePropsBtn.topAnchor.constraint(equalTo: propsStack.bottomAnchor, constant: 4),
            morePropsBtn.leadingAnchor.constraint(equalTo: headerContainer.leadingAnchor, constant: 20),
            morePropsBtn.trailingAnchor.constraint(equalTo: headerContainer.trailingAnchor, constant: -20),

            div1.topAnchor.constraint(equalTo: morePropsBtn.bottomAnchor, constant: 10),
            div1.leadingAnchor.constraint(equalTo: headerContainer.leadingAnchor, constant: 20),
            div1.trailingAnchor.constraint(equalTo: headerContainer.trailingAnchor, constant: -20),
            div1.heightAnchor.constraint(equalToConstant: 1.0 / UIScreen.main.scale),

            commentBtn.topAnchor.constraint(equalTo: div1.bottomAnchor, constant: 4),
            commentBtn.leadingAnchor.constraint(equalTo: headerContainer.leadingAnchor, constant: 20),
            commentBtn.trailingAnchor.constraint(equalTo: headerContainer.trailingAnchor, constant: -20),

            div2.topAnchor.constraint(equalTo: commentBtn.bottomAnchor, constant: 4),
            div2.leadingAnchor.constraint(equalTo: headerContainer.leadingAnchor, constant: 20),
            div2.trailingAnchor.constraint(equalTo: headerContainer.trailingAnchor, constant: -20),
            div2.heightAnchor.constraint(equalToConstant: 1.0 / UIScreen.main.scale),
            div2.bottomAnchor.constraint(equalTo: headerContainer.bottomAnchor, constant: -10)
        ])

        tableView.tableHeaderView = headerContainer
    }

    private func rebuildPropertyRows() {
        propsStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let nonTitleProps = database.properties.filter { $0.kind != .title }
        let collapsedLimit = 7
        let shown = showAllProperties ? nonTitleProps : Array(nonTitleProps.prefix(collapsedLimit))

        for prop in shown {
            propsStack.addArrangedSubview(makePropertyRow(prop))
        }

        let remaining = nonTitleProps.count - collapsedLimit
        if remaining > 0 {
            morePropsBtn.isHidden = false
            var cfg = UIButton.Configuration.plain()
            cfg.baseForegroundColor = MossTheme.secondaryInk
            cfg.contentInsets = NSDirectionalEdgeInsets(top: 6, leading: 0, bottom: 6, trailing: 0)
            let chevron = MossIcons.phosphor("caret-down", size: 12)
            cfg.image = showAllProperties
                ? UIGraphicsImageRenderer(size: chevron.size).image { ctx in
                    ctx.cgContext.translateBy(x: chevron.size.width / 2, y: chevron.size.height / 2)
                    ctx.cgContext.rotate(by: .pi)
                    chevron.draw(in: CGRect(x: -chevron.size.width / 2, y: -chevron.size.height / 2, width: chevron.size.width, height: chevron.size.height))
                }.withRenderingMode(.alwaysTemplate)
                : chevron
            cfg.imagePadding = 6
            var attr = AttributedString(showAllProperties ? "Hide \(remaining) properties" : "\(remaining) more properties")
            attr.font = MossTheme.uiFont(size: 13.5, weight: .medium)
            cfg.attributedTitle = attr
            morePropsBtn.configuration = cfg
        } else {
            morePropsBtn.isHidden = true
        }
        resizeHeaderIfNeeded()
    }

    private func makePropertyRow(_ prop: Property) -> UIView {
        let row = UIView()
        let icon = UIImageView(image: MossIcons.phosphor(MossIcons.iconName(for: prop.kind), size: 15))
        icon.tintColor = MossTheme.secondaryInk
        icon.translatesAutoresizingMaskIntoConstraints = false

        let nameLbl = UILabel()
        nameLbl.text = prop.name
        nameLbl.font = MossTheme.uiFont(size: 14)
        nameLbl.textColor = MossTheme.secondaryInk
        nameLbl.translatesAutoresizingMaskIntoConstraints = false

        let cell = record.cells[prop.id]
        let valueBtn = UIButton(type: .system)
        valueBtn.translatesAutoresizingMaskIntoConstraints = false
        valueBtn.contentHorizontalAlignment = .leading

        let display = cell?.display ?? ""
        if prop.kind == .checkbox {
            let checked = record.values[prop.id]?.boolValue ?? false
            valueBtn.setImage(MossIcons.phosphor(checked ? "check-square" : "square", size: 18), for: .normal)
            valueBtn.tintColor = checked ? MossTheme.accent : MossTheme.secondaryInk
        } else if prop.kind == .button {
            var cfg = UIButton.Configuration.filled()
            cfg.baseBackgroundColor = MossTheme.elevated
            cfg.baseForegroundColor = MossTheme.ink
            cfg.cornerStyle = .medium
            cfg.contentInsets = NSDirectionalEdgeInsets(top: 4, leading: 10, bottom: 4, trailing: 10)
            var attr = AttributedString(display.isEmpty ? prop.name : display)
            attr.font = MossTheme.uiFont(size: 13, weight: .medium)
            cfg.attributedTitle = attr
            valueBtn.configuration = cfg
        } else if let color = cell?.color, !display.isEmpty, (prop.kind == .select || prop.kind == .status) {
            var cfg = UIButton.Configuration.filled()
            cfg.baseBackgroundColor = MossTheme.optionBackground(color)
            cfg.baseForegroundColor = MossTheme.optionInk(color)
            cfg.cornerStyle = .medium
            cfg.contentInsets = NSDirectionalEdgeInsets(top: 4, leading: 9, bottom: 4, trailing: 9)
            var attr = AttributedString(display)
            attr.font = MossTheme.uiFont(size: 13.5, weight: .medium)
            cfg.attributedTitle = attr
            valueBtn.configuration = cfg
        } else {
            var cfg = UIButton.Configuration.plain()
            cfg.contentInsets = .zero
            cfg.baseForegroundColor = display.isEmpty ? MossTheme.mutedInk : MossTheme.ink
            var attr = AttributedString(display.isEmpty ? "Empty" : display)
            attr.font = MossTheme.uiFont(size: 14.5)
            cfg.attributedTitle = attr
            valueBtn.configuration = cfg
        }

        valueBtn.addAction(UIAction { [weak self] _ in
            self?.editProperty(prop)
        }, for: .touchUpInside)

        row.addSubview(icon)
        row.addSubview(nameLbl)
        row.addSubview(valueBtn)

        NSLayoutConstraint.activate([
            row.heightAnchor.constraint(greaterThanOrEqualToConstant: 36),
            icon.leadingAnchor.constraint(equalTo: row.leadingAnchor),
            icon.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: 16),
            icon.heightAnchor.constraint(equalToConstant: 16),

            nameLbl.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 8),
            nameLbl.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            nameLbl.widthAnchor.constraint(equalToConstant: 112),

            valueBtn.leadingAnchor.constraint(equalTo: nameLbl.trailingAnchor, constant: 10),
            valueBtn.trailingAnchor.constraint(lessThanOrEqualTo: row.trailingAnchor),
            valueBtn.centerYAnchor.constraint(equalTo: row.centerYAnchor)
        ])
        return row
    }

    private func editProperty(_ prop: Property) {
        MossHaptics.tap()
        switch prop.kind {
        case .checkbox:
            let next = !(record.values[prop.id]?.boolValue ?? false)
            savePropertyValue(prop.id, value: next)
        case .button:
            try? coordinator.bridge.executeRecordButton(databaseId: database.id, recordId: record.id, propertyId: prop.id)
            MossHaptics.success()
            reloadRecordContext()
        case .select, .status:
            let sheet = UIAlertController(title: prop.name, message: nil, preferredStyle: .actionSheet)
            for opt in prop.options {
                sheet.addAction(UIAlertAction(title: opt.name, style: .default) { [weak self] _ in
                    self?.savePropertyValue(prop.id, value: opt.name)
                })
            }
            sheet.addAction(UIAlertAction(title: "Clear", style: .destructive) { [weak self] _ in
                self?.savePropertyValue(prop.id, value: NSNull())
            })
            sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
            present(sheet, animated: true)
        case .multiSelect:
            let current = Set(record.values[prop.id]?.arrayValue?.compactMap(\.stringValue) ?? [])
            let sheet = UIAlertController(title: prop.name, message: "Tap to toggle option", preferredStyle: .actionSheet)
            for opt in prop.options {
                let mark = current.contains(opt.name) ? "✓ " : ""
                sheet.addAction(UIAlertAction(title: mark + opt.name, style: .default) { [weak self] _ in
                    var updated = current
                    if updated.contains(opt.name) { updated.remove(opt.name) } else { updated.insert(opt.name) }
                    self?.savePropertyValue(prop.id, value: Array(updated).sorted())
                })
            }
            sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
            present(sheet, animated: true)
        case .person:
            let people = (try? coordinator.bridge.mobilePrefs().people) ?? []
            let sheet = UIAlertController(title: prop.name, message: nil, preferredStyle: .actionSheet)
            for p in people {
                sheet.addAction(UIAlertAction(title: p.name, style: .default) { [weak self] _ in
                    self?.savePropertyValue(prop.id, value: [p.name])
                })
            }
            sheet.addAction(UIAlertAction(title: "Clear", style: .destructive) { [weak self] _ in
                self?.savePropertyValue(prop.id, value: NSNull())
            })
            sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
            present(sheet, animated: true)
        case .createdTime, .editedTime, .uniqueId, .formula, .rollup:
            break
        default:
            let alert = UIAlertController(title: prop.name, message: prop.kind == .date ? "YYYY-MM-DD" : nil, preferredStyle: .alert)
            alert.addTextField { tf in
                if prop.kind == .number {
                    tf.keyboardType = .decimalPad
                    if let n = self.record.values[prop.id]?.numberValue { tf.text = "\(n)" }
                } else {
                    tf.text = self.record.cells[prop.id]?.display
                }
            }
            alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
            alert.addAction(UIAlertAction(title: "Save", style: .default) { [weak self] _ in
                let raw = alert.textFields?.first?.text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                if raw.isEmpty {
                    self?.savePropertyValue(prop.id, value: NSNull())
                } else if prop.kind == .number, let num = Double(raw) {
                    self?.savePropertyValue(prop.id, value: num)
                } else if prop.kind == .place {
                    self?.savePropertyValue(prop.id, value: ["name": raw, "address": raw, "lat": -33.8688, "lng": 151.2093])
                } else {
                    self?.savePropertyValue(prop.id, value: raw)
                }
            })
            present(alert, animated: true)
        }
    }

    private func savePropertyValue(_ propertyId: String, value: Any) {
        try? coordinator.bridge.updateRecord(recordId: record.id, values: [propertyId: value])
        reloadRecordContext()
    }

    private func reloadRecordContext() {
        if let fresh = try? coordinator.bridge.openPage(pageId: page.id, recordVisit: false),
           let ctx = fresh.recordContext
        {
            payload = fresh
            page = fresh.page
            database = ctx.database
            record = ctx.record
            rebuildPropertyRows()
            coordinator.notifyDataChanged()
        }
    }

    private func resizeHeaderIfNeeded() {
        let w = tableView.bounds.width
        guard w > 0 else { return }
        let target = headerContainer.systemLayoutSizeFitting(
            CGSize(width: w, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        )
        if abs(headerContainer.frame.height - target.height) > 0.5 || abs(headerContainer.frame.width - w) > 0.5 {
            headerContainer.frame = CGRect(x: 0, y: 0, width: w, height: target.height)
            tableView.tableHeaderView = headerContainer
        }
    }

    private func wireAccessoryBar() {
        accessoryBar.onInsertBlock = { [weak self] in self?.presentBlockPicker() }
        accessoryBar.onTurnInto = { [weak self] in self?.presentBlockPicker() }
        accessoryBar.onDismissKeyboard = { [weak self] in self?.view.endEditing(true) }
    }

    private func presentBlockPicker() {
        let vc = BlockPickerSheetViewController(title: "Insert block")
        vc.onSelect = { [weak self] kind in
            guard let self else { return }
            let b = Block(pageId: self.page.id, kind: kind, text: "", sortOrder: self.blocks.count)
            self.blocks.append(b)
            self.scheduleSave()
            self.tableView.reloadData()
        }
        if let sheet = vc.sheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
        }
        present(vc, animated: true)
    }

    private func presentComments() {
        let vc = CommentsSheetViewController(coordinator: coordinator, workspaceId: page.workspaceId, pageId: page.id)
        if let sheet = vc.sheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
        }
        present(vc, animated: true)
    }

    private func presentPageActions() {
        MossHaptics.tap()
        flushSave()
        let words = blocks.reduce(0) { $0 + $1.text.split(whereSeparator: \.isWhitespace).count }
        let vc = PageActionsSheetViewController(
            page: page,
            breadcrumbText: database.name,
            isFavorite: isFavorite,
            isLocked: isLocked,
            wordCount: words,
            commentCount: payload.commentCount
        )
        vc.onFontChanged = { [weak self] font in
            guard let self else { return }
            if let updated = try? self.coordinator.bridge.updatePage(pageId: self.page.id, font: font) {
                self.page = updated
                self.titleField.font = MossTheme.pageFont(font, size: 30, weight: .bold, smallText: updated.settings.smallText)
                self.tableView.reloadData()
            }
        }
        vc.onToggleFavorite = { [weak self] in
            guard let self else { return }
            self.isFavorite = (try? self.coordinator.bridge.toggleFavorite(workspaceId: self.page.workspaceId, pageId: self.page.id)) ?? self.isFavorite
            self.coordinator.notifyDataChanged()
        }
        vc.onShare = { [weak self] in
            guard let self else { return }
            let activity = UIActivityViewController(activityItems: [self.record.displayTitle], applicationActivities: nil)
            self.present(activity, animated: true)
        }
        vc.onMoveToTrash = { [weak self] in
            guard let self else { return }
            try? self.coordinator.bridge.deletePage(pageId: self.page.id)
            self.coordinator.notifyDataChanged()
            self.navigationController?.popViewController(animated: true)
        }
        vc.onOpenComments = { [weak self] in self?.presentComments() }

        if let sheet = vc.sheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
            sheet.preferredCornerRadius = 24
        }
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
}

extension RecordPageViewController: UITextViewDelegate {
    public func textViewDidChange(_ textView: UITextView) {
        guard textView === titleField else { return }
        let newTitle = textView.text ?? ""
        titlePlaceholder.isHidden = !newTitle.isEmpty
        topBar.configure(title: newTitle.isEmpty ? "New page" : newTitle, subtitle: database.name, icon: page.icon)
        resizeHeaderIfNeeded()
        try? coordinator.bridge.updateRecord(recordId: record.id, title: newTitle)
        coordinator.notifyDataChanged()
    }
}

extension RecordPageViewController: UITableViewDataSource, UITableViewDelegate {
    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        blocks.count
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        guard let cell = tableView.dequeueReusableCell(withIdentifier: BlockTextCell.reuseId, for: indexPath) as? BlockTextCell else {
            return UITableViewCell()
        }
        let block = blocks[indexPath.row]
        cell.configure(block: block, listIndex: indexPath.row + 1, settings: page.settings, isLocked: isLocked, accessoryBar: accessoryBar)
        let bid = block.id
        cell.onTextChanged = { [weak self] text in
            guard let self, let idx = self.blocks.firstIndex(where: { $0.id == bid }) else { return }
            self.blocks[idx].text = text
            self.scheduleSave()
        }
        cell.onHeightChanged = { [weak self] in
            UIView.performWithoutAnimation {
                self?.tableView.beginUpdates()
                self?.tableView.endUpdates()
            }
        }
        cell.onReturnPressed = { [weak self] in
            guard let self, let idx = self.blocks.firstIndex(where: { $0.id == bid }) else { return }
            let next = Block(pageId: self.page.id, kind: .paragraph, text: "", sortOrder: idx + 1)
            self.blocks.insert(next, at: idx + 1)
            self.scheduleSave()
            self.tableView.reloadData()
        }
        cell.onToggleTodo = { [weak self] in
            guard let self, let idx = self.blocks.firstIndex(where: { $0.id == bid }) else { return }
            self.blocks[idx].checked.toggle()
            try? self.coordinator.bridge.setTodoChecked(pageId: self.page.id, blockId: bid, checked: self.blocks[idx].checked)
            self.tableView.reloadRows(at: [IndexPath(row: idx, section: 0)], with: .none)
        }
        return cell
    }

    public func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let y = scrollView.contentOffset.y + scrollView.adjustedContentInset.top
        topBar.setScrollProgress((y - 36) / 36.0)
        let delta = y - lastScrollY
        lastScrollY = y
        if y < 18 {
            coordinator.navigationController.setBottomBarHiddenForScroll(false)
        } else if delta > 14 {
            coordinator.navigationController.setBottomBarHiddenForScroll(true)
        } else if delta < -10 {
            coordinator.navigationController.setBottomBarHiddenForScroll(false)
        }
    }
}
