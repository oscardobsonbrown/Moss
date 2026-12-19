import UIKit

/// Full Database Page controller matching `00:39–01:36`:
/// - Sticky header (`< Wishlist / Command Centre`)
/// - Emoji + large title above a rounded database container
/// - Inline toolbar: View switcher pill, in-place morphing Search bar + keyboard `Done` bar,
///   Filter, View Settings nested sheet, Blue `+ | ⌄` split button + multi-detent Templates sheet
/// - Instant switching across all 10 native UIKit database views
public final class DatabaseViewController: UIViewController {
    private let coordinator: MossAppCoordinator
    private var payload: OpenPagePayload
    private var page: Page
    private var viewData: DatabaseViewData
    private var isFavorite: Bool
    private var isLocked: Bool

    private let topBar = MossPageTopBar()
    private let pageHeader = UIView()
    private let emojiLabel = UILabel()
    private let titleLabel = UILabel()

    private let dbContainer = UIView()
    private let toolbarRow = UIView()
    private let viewSwitcherBtn = ViewSwitcherPillButton()
    private let normalControlsStack = UIStackView()
    private let searchBtn = UIButton(type: .system)
    private let filterBtn = UIButton(type: .system)
    private let settingsBtn = UIButton(type: .system)
    private let splitBlueContainer = UIView()
    private let inlineSearchField = UITextField()
    private let viewHost = UIView()

    private var isInlineSearching = false
    private var searchQuery = ""
    private var currentRenderer: UIView?
    private var scrollDragAccumulator: CGFloat = 0

    public init(coordinator: MossAppCoordinator, payload: OpenPagePayload) {
        self.coordinator = coordinator
        self.payload = payload
        self.page = payload.page
        self.isFavorite = payload.isFavorite
        self.isLocked = payload.isLocked
        guard let vd = payload.databaseView else {
            fatalError("DatabaseViewController initialized without databaseView payload")
        }
        self.viewData = vd
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.canvas
        setupTopBar()
        setupPageHeader()
        setupDatabaseContainer()
        setupToolbar()
        renderActiveView()

        NotificationCenter.default.addObserver(
            self,
            selector: #selector(handleDataChanged),
            name: .mossDataDidChange,
            object: nil
        )
    }

    @objc private func handleDataChanged() {
        reloadDatabaseData(viewId: viewData.activeView.id)
    }

    private func setupTopBar() {
        topBar.translatesAutoresizingMaskIntoConstraints = false
        topBar.configure(title: page.displayTitle, subtitle: payload.breadcrumb.last?.title ?? "Private", icon: page.icon)
        topBar.onBack = { [weak self] in
            self?.navigationController?.popViewController(animated: true)
        }
        topBar.onMore = { [weak self] in self?.presentPageActions() }

        view.addSubview(topBar)
        NSLayoutConstraint.activate([
            topBar.topAnchor.constraint(equalTo: view.topAnchor),
            topBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            topBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            topBar.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 48)
        ])
    }

    private func setupPageHeader() {
        pageHeader.translatesAutoresizingMaskIntoConstraints = false
        pageHeader.clipsToBounds = true

        emojiLabel.translatesAutoresizingMaskIntoConstraints = false
        emojiLabel.text = page.icon.isEmpty ? "📊" : page.icon
        emojiLabel.font = MossTheme.uiFont(size: 44)

        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        titleLabel.text = page.displayTitle
        titleLabel.font = MossTheme.pageFont(page.settings.font, size: 30, weight: .bold, smallText: page.settings.smallText)
        titleLabel.textColor = MossTheme.ink

        pageHeader.addSubview(emojiLabel)
        pageHeader.addSubview(titleLabel)
        view.addSubview(pageHeader)

        NSLayoutConstraint.activate([
            pageHeader.topAnchor.constraint(equalTo: topBar.bottomAnchor),
            pageHeader.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 18),
            pageHeader.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -18),
            pageHeader.heightAnchor.constraint(equalToConstant: 102),

            emojiLabel.topAnchor.constraint(equalTo: pageHeader.topAnchor, constant: 4),
            emojiLabel.leadingAnchor.constraint(equalTo: pageHeader.leadingAnchor),

            titleLabel.topAnchor.constraint(equalTo: emojiLabel.bottomAnchor, constant: 4),
            titleLabel.leadingAnchor.constraint(equalTo: pageHeader.leadingAnchor),
            titleLabel.trailingAnchor.constraint(equalTo: pageHeader.trailingAnchor)
        ])
    }

    private func setupDatabaseContainer() {
        dbContainer.translatesAutoresizingMaskIntoConstraints = false
        dbContainer.backgroundColor = MossTheme.surface
        dbContainer.layer.cornerRadius = 18
        dbContainer.layer.cornerCurve = .continuous
        dbContainer.layer.maskedCorners = [.layerMinXMinYCorner, .layerMaxXMinYCorner]
        dbContainer.layer.borderWidth = 1
        dbContainer.layer.borderColor = MossTheme.hairline.cgColor
        dbContainer.clipsToBounds = true

        toolbarRow.translatesAutoresizingMaskIntoConstraints = false
        viewHost.translatesAutoresizingMaskIntoConstraints = false

        dbContainer.addSubview(toolbarRow)
        dbContainer.addSubview(viewHost)
        view.addSubview(dbContainer)

        NSLayoutConstraint.activate([
            dbContainer.topAnchor.constraint(equalTo: pageHeader.bottomAnchor, constant: 8),
            dbContainer.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 8),
            dbContainer.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -8),
            dbContainer.bottomAnchor.constraint(equalTo: view.bottomAnchor),

            toolbarRow.topAnchor.constraint(equalTo: dbContainer.topAnchor, constant: 8),
            toolbarRow.leadingAnchor.constraint(equalTo: dbContainer.leadingAnchor, constant: 12),
            toolbarRow.trailingAnchor.constraint(equalTo: dbContainer.trailingAnchor, constant: -12),
            toolbarRow.heightAnchor.constraint(equalToConstant: 40),

            viewHost.topAnchor.constraint(equalTo: toolbarRow.bottomAnchor, constant: 4),
            viewHost.leadingAnchor.constraint(equalTo: dbContainer.leadingAnchor),
            viewHost.trailingAnchor.constraint(equalTo: dbContainer.trailingAnchor),
            viewHost.bottomAnchor.constraint(equalTo: dbContainer.bottomAnchor)
        ])
    }

    private func setupToolbar() {
        // Left: View Switcher Pill (`⊞ Wishlist ⌄`)
        viewSwitcherBtn.translatesAutoresizingMaskIntoConstraints = false
        viewSwitcherBtn.accessibilityIdentifier = "moss.db.viewSwitcher"
        viewSwitcherBtn.addAction(UIAction { [weak self] _ in self?.presentViewSwitcher() }, for: .touchUpInside)

        // Right normal controls: Search, Filter, Settings, Blue Split `+ | ⌄`
        searchBtn.setImage(MossIcons.phosphor("magnifying-glass", size: 17), for: .normal)
        searchBtn.tintColor = MossTheme.secondaryInk
        searchBtn.accessibilityLabel = "Search database"
        searchBtn.addAction(UIAction { [weak self] _ in self?.setInlineSearch(active: true) }, for: .touchUpInside)

        filterBtn.setImage(MossIcons.phosphor("funnel-simple", size: 17), for: .normal)
        filterBtn.tintColor = MossTheme.secondaryInk
        filterBtn.accessibilityLabel = "Filter"
        filterBtn.addAction(UIAction { [weak self] _ in self?.presentViewSettings() }, for: .touchUpInside)

        settingsBtn.setImage(MossIcons.phosphor("sliders-horizontal", size: 17), for: .normal)
        settingsBtn.tintColor = MossTheme.secondaryInk
        settingsBtn.accessibilityLabel = "View settings"
        settingsBtn.accessibilityIdentifier = "moss.db.settings"
        settingsBtn.addAction(UIAction { [weak self] _ in self?.presentViewSettings() }, for: .touchUpInside)

        for b in [searchBtn, filterBtn, settingsBtn] {
            b.translatesAutoresizingMaskIntoConstraints = false
            b.widthAnchor.constraint(equalToConstant: 32).isActive = true
            b.heightAnchor.constraint(equalToConstant: 32).isActive = true
        }

        // Blue Split Button `+ | ⌄` matching `00:39`, `00:55`, `01:33`
        splitBlueContainer.translatesAutoresizingMaskIntoConstraints = false
        splitBlueContainer.backgroundColor = MossTheme.accent
        splitBlueContainer.layer.cornerRadius = 9
        splitBlueContainer.layer.cornerCurve = .continuous
        splitBlueContainer.clipsToBounds = true

        let plusBtn = UIButton(type: .system)
        plusBtn.translatesAutoresizingMaskIntoConstraints = false
        plusBtn.setImage(MossIcons.phosphor("plus", size: 15), for: .normal)
        plusBtn.tintColor = .white
        plusBtn.accessibilityLabel = "New record"
        plusBtn.accessibilityIdentifier = "moss.db.newRecord"
        plusBtn.addAction(UIAction { [weak self] _ in self?.createNewRecord(values: [:]) }, for: .touchUpInside)

        let splitDiv = UIView()
        splitDiv.translatesAutoresizingMaskIntoConstraints = false
        splitDiv.backgroundColor = UIColor.white.withAlphaComponent(0.24)

        let chevBtn = UIButton(type: .system)
        chevBtn.translatesAutoresizingMaskIntoConstraints = false
        chevBtn.setImage(MossIcons.phosphor("caret-down", size: 12), for: .normal)
        chevBtn.tintColor = .white
        chevBtn.accessibilityLabel = "Database templates"
        chevBtn.addAction(UIAction { [weak self] _ in self?.presentTemplatesSheet() }, for: .touchUpInside)

        splitBlueContainer.addSubview(plusBtn)
        splitBlueContainer.addSubview(splitDiv)
        splitBlueContainer.addSubview(chevBtn)
        NSLayoutConstraint.activate([
            splitBlueContainer.heightAnchor.constraint(equalToConstant: 32),
            plusBtn.leadingAnchor.constraint(equalTo: splitBlueContainer.leadingAnchor),
            plusBtn.topAnchor.constraint(equalTo: splitBlueContainer.topAnchor),
            plusBtn.bottomAnchor.constraint(equalTo: splitBlueContainer.bottomAnchor),
            plusBtn.widthAnchor.constraint(equalToConstant: 32),

            splitDiv.leadingAnchor.constraint(equalTo: plusBtn.trailingAnchor),
            splitDiv.topAnchor.constraint(equalTo: splitBlueContainer.topAnchor, constant: 6),
            splitDiv.bottomAnchor.constraint(equalTo: splitBlueContainer.bottomAnchor, constant: -6),
            splitDiv.widthAnchor.constraint(equalToConstant: 1),

            chevBtn.leadingAnchor.constraint(equalTo: splitDiv.trailingAnchor),
            chevBtn.trailingAnchor.constraint(equalTo: splitBlueContainer.trailingAnchor),
            chevBtn.topAnchor.constraint(equalTo: splitBlueContainer.topAnchor),
            chevBtn.bottomAnchor.constraint(equalTo: splitBlueContainer.bottomAnchor),
            chevBtn.widthAnchor.constraint(equalToConstant: 26)
        ])

        normalControlsStack.axis = .horizontal
        normalControlsStack.alignment = .center
        normalControlsStack.spacing = 4
        normalControlsStack.translatesAutoresizingMaskIntoConstraints = false
        normalControlsStack.addArrangedSubview(searchBtn)
        normalControlsStack.addArrangedSubview(filterBtn)
        normalControlsStack.addArrangedSubview(settingsBtn)
        normalControlsStack.addArrangedSubview(splitBlueContainer)

        // Inline Search field (hidden until magnifying glass tapped, matching `01:25–01:27`)
        inlineSearchField.translatesAutoresizingMaskIntoConstraints = false
        inlineSearchField.font = MossTheme.uiFont(size: 14.5)
        inlineSearchField.textColor = MossTheme.ink
        inlineSearchField.backgroundColor = MossTheme.card
        inlineSearchField.layer.cornerRadius = 10
        inlineSearchField.layer.cornerCurve = .continuous
        inlineSearchField.attributedPlaceholder = NSAttributedString(
            string: "Type to search…",
            attributes: [.foregroundColor: MossTheme.mutedInk]
        )
        let leftIconWrap = UIView(frame: CGRect(x: 0, y: 0, width: 30, height: 32))
        let sIcon = UIImageView(image: MossIcons.phosphor("magnifying-glass", size: 15))
        sIcon.tintColor = MossTheme.secondaryInk
        sIcon.frame = CGRect(x: 9, y: 8.5, width: 15, height: 15)
        leftIconWrap.addSubview(sIcon)
        inlineSearchField.leftView = leftIconWrap
        inlineSearchField.leftViewMode = .always
        inlineSearchField.clearButtonMode = .whileEditing
        inlineSearchField.alpha = 0
        inlineSearchField.isHidden = true
        inlineSearchField.addTarget(self, action: #selector(inlineSearchChanged), for: .editingChanged)

        // Floating "Done" accessory pill above keyboard (matching `01:26`)
        let doneToolbar = UIView(frame: CGRect(x: 0, y: 0, width: 390, height: 42))
        doneToolbar.backgroundColor = .clear
        let doneBtn = UIButton(type: .system)
        var dCfg = UIButton.Configuration.glass()
        var dAttr = AttributedString("Done")
        dAttr.font = MossTheme.uiFont(size: 14.5, weight: .semibold)
        dCfg.attributedTitle = dAttr
        dCfg.baseForegroundColor = MossTheme.accent
        dCfg.cornerStyle = .capsule
        doneBtn.configuration = dCfg
        doneBtn.translatesAutoresizingMaskIntoConstraints = false
        doneBtn.addAction(UIAction { [weak self] _ in self?.setInlineSearch(active: false) }, for: .touchUpInside)
        doneToolbar.addSubview(doneBtn)
        NSLayoutConstraint.activate([
            doneBtn.trailingAnchor.constraint(equalTo: doneToolbar.trailingAnchor, constant: -14),
            doneBtn.centerYAnchor.constraint(equalTo: doneToolbar.centerYAnchor)
        ])
        inlineSearchField.inputAccessoryView = doneToolbar

        toolbarRow.addSubview(viewSwitcherBtn)
        toolbarRow.addSubview(normalControlsStack)
        toolbarRow.addSubview(inlineSearchField)

        NSLayoutConstraint.activate([
            viewSwitcherBtn.leadingAnchor.constraint(equalTo: toolbarRow.leadingAnchor),
            viewSwitcherBtn.centerYAnchor.constraint(equalTo: toolbarRow.centerYAnchor),

            normalControlsStack.trailingAnchor.constraint(equalTo: toolbarRow.trailingAnchor),
            normalControlsStack.centerYAnchor.constraint(equalTo: toolbarRow.centerYAnchor),

            inlineSearchField.leadingAnchor.constraint(equalTo: viewSwitcherBtn.trailingAnchor, constant: 10),
            inlineSearchField.trailingAnchor.constraint(equalTo: toolbarRow.trailingAnchor),
            inlineSearchField.centerYAnchor.constraint(equalTo: toolbarRow.centerYAnchor),
            inlineSearchField.heightAnchor.constraint(equalToConstant: 34)
        ])

        refreshToolbarLabels()
    }

    private func refreshToolbarLabels() {
        let v = viewData.activeView
        viewSwitcherBtn.configure(
            icon: MossIcons.phosphor(MossIcons.iconName(for: v.kind), size: 15),
            title: v.name
        )

        filterBtn.tintColor = viewData.activeView.query.filter != nil ? MossTheme.accent : MossTheme.secondaryInk
    }

    private func setInlineSearch(active: Bool) {
        guard active != isInlineSearching else { return }
        isInlineSearching = active
        MossHaptics.tap()
        if active {
            inlineSearchField.isHidden = false
            MossMotion.spring(duration: 0.28, bounce: 0.1) {
                self.normalControlsStack.alpha = 0
                self.inlineSearchField.alpha = 1
            }
            inlineSearchField.becomeFirstResponder()
        } else {
            inlineSearchField.resignFirstResponder()
            if !searchQuery.isEmpty {
                searchQuery = ""
                inlineSearchField.text = ""
                reloadDatabaseData(viewId: viewData.activeView.id)
            }
            MossMotion.spring(duration: 0.26, bounce: 0.1) {
                self.inlineSearchField.alpha = 0
                self.normalControlsStack.alpha = 1
            } completion: { _ in
                self.inlineSearchField.isHidden = true
            }
        }
    }

    @objc private func inlineSearchChanged() {
        searchQuery = inlineSearchField.text ?? ""
        reloadDatabaseData(viewId: viewData.activeView.id)
    }

    private func reloadDatabaseData(viewId: String?) {
        guard let fresh = try? coordinator.bridge.databaseViewData(
            databaseId: viewData.database.id,
            viewId: viewId,
            search: searchQuery
        ) else { return }
        let kindChanged = fresh.activeView.kind != viewData.activeView.kind
        viewData = fresh
        refreshToolbarLabels()
        if kindChanged {
            // D44: Database view switches are always instant
            renderActiveView()
        } else {
            updateCurrentRenderer()
        }
    }

    private func makeActions() -> DatabaseViewActions {
        DatabaseViewActions(
            onOpenRecord: { [weak self] recId in
                self?.coordinator.openRecord(recordId: recId)
            },
            onCreateRecord: { [weak self] defaults in
                self?.createNewRecord(values: defaults)
            },
            onDeleteRecord: { [weak self] recId in
                guard let self else { return }
                try? self.coordinator.bridge.deleteRecord(recordId: recId)
                MossHaptics.lift()
                self.coordinator.notifyDataChanged()
            },
            onExecuteButton: { [weak self] recId, propId in
                guard let self else { return }
                try? self.coordinator.bridge.executeRecordButton(
                    databaseId: self.viewData.database.id,
                    recordId: recId,
                    propertyId: propId
                )
                MossHaptics.success()
                self.reloadDatabaseData(viewId: self.viewData.activeView.id)
            },
            onMoveBoardCard: { [weak self] recId, propId, newVal in
                guard let self else { return }
                let val: Any = newVal.isEmpty ? NSNull() : newVal
                try? self.coordinator.bridge.updateRecord(recordId: recId, values: [propId: val])
                self.reloadDatabaseData(viewId: self.viewData.activeView.id)
            },
            onScrollDelta: { [weak self] y, delta in
                guard let self else { return }
                if y <= 8 {
                    self.scrollDragAccumulator = 0
                    self.coordinator.navigationController.setBottomBarHiddenForScroll(false)
                    return
                }
                if (delta > 0 && self.scrollDragAccumulator < 0) || (delta < 0 && self.scrollDragAccumulator > 0) {
                    self.scrollDragAccumulator = 0
                }
                self.scrollDragAccumulator += delta
                if self.scrollDragAccumulator > 48 {
                    self.scrollDragAccumulator = 0
                    self.coordinator.navigationController.setBottomBarHiddenForScroll(true)
                } else if self.scrollDragAccumulator < -28 {
                    self.scrollDragAccumulator = 0
                    self.coordinator.navigationController.setBottomBarHiddenForScroll(false)
                }
            }
        )
    }

    private func renderActiveView() {
        currentRenderer?.removeFromSuperview()
        let actions = makeActions()
        let monday = (try? coordinator.bridge.mobilePrefs().startWeekOnMonday) ?? true

        let view: UIView = switch viewData.activeView.kind {
        case .table: MossTableViewRenderer(data: viewData, actions: actions)
        case .gallery: MossGalleryViewRenderer(data: viewData, actions: actions)
        case .list: MossListViewRenderer(data: viewData, actions: actions)
        case .board: MossBoardViewRenderer(data: viewData, actions: actions)
        case .calendar: MossCalendarViewRenderer(data: viewData, actions: actions, startWeekOnMonday: monday)
        case .timeline: MossTimelineViewRenderer(data: viewData, actions: actions)
        case .chart: MossChartViewRenderer(data: viewData)
        case .feed: MossFeedViewRenderer(data: viewData, actions: actions)
        case .map: MossMapViewRenderer(data: viewData, actions: actions)
        case .dashboard: MossDashboardViewRenderer(data: viewData, actions: actions)
        }
        view.translatesAutoresizingMaskIntoConstraints = false
        viewHost.addSubview(view)
        NSLayoutConstraint.activate([
            view.topAnchor.constraint(equalTo: viewHost.topAnchor),
            view.bottomAnchor.constraint(equalTo: viewHost.bottomAnchor),
            view.leadingAnchor.constraint(equalTo: viewHost.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: viewHost.trailingAnchor)
        ])
        currentRenderer = view
    }

    private func updateCurrentRenderer() {
        switch currentRenderer {
        case let v as MossTableViewRenderer: v.update(viewData)
        case let v as MossGalleryViewRenderer: v.update(viewData)
        case let v as MossListViewRenderer: v.update(viewData)
        case let v as MossBoardViewRenderer: v.update(viewData)
        case let v as MossCalendarViewRenderer: v.update(viewData)
        case let v as MossTimelineViewRenderer: v.update(viewData)
        case let v as MossChartViewRenderer: v.update(viewData)
        case let v as MossFeedViewRenderer: v.update(viewData)
        case let v as MossMapViewRenderer: v.update(viewData)
        case let v as MossDashboardViewRenderer: v.update(viewData)
        default: renderActiveView()
        }
    }

    private func createNewRecord(values: [String: Any], templateId: String? = nil) {
        MossHaptics.tap()
        guard let recPage = try? coordinator.bridge.createRecord(
            databaseId: viewData.database.id,
            title: "",
            values: values,
            templateId: templateId
        ) else { return }
        coordinator.openPage(pageId: recPage.id, focusTitle: true)
    }

    private func presentViewSwitcher() {
        MossHaptics.tap()
        let vc = ViewSwitcherSheetViewController(database: viewData.database, activeViewId: viewData.activeView.id)
        vc.onSelectView = { [weak self] view in
            MossHaptics.tick()
            self?.reloadDatabaseData(viewId: view.id)
        }
        vc.onCreateView = { [weak self] name, kind in
            guard let self else { return }
            if let db = try? self.coordinator.bridge.createView(databaseId: self.viewData.database.id, name: name, kind: kind),
               let newest = db.views.last
            {
                self.reloadDatabaseData(viewId: newest.id)
            }
        }
        vc.onDeleteView = { [weak self] view in
            guard let self else { return }
            if let db = try? self.coordinator.bridge.deleteView(databaseId: self.viewData.database.id, viewId: view.id) {
                self.reloadDatabaseData(viewId: db.views.first?.id)
            }
        }
        if let sheet = vc.sheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
            sheet.preferredCornerRadius = 24
        }
        present(vc, animated: true)
    }

    private func presentTemplatesSheet() {
        MossHaptics.tap()
        let vc = DatabaseTemplatesSheetViewController(bridge: coordinator.bridge, databaseId: viewData.database.id)
        vc.onSelectTemplate = { [weak self] tpl in
            self?.createNewRecord(values: [:], templateId: tpl.id)
        }
        if let sheet = vc.sheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
            sheet.preferredCornerRadius = 24
        }
        present(vc, animated: true)
    }

    private func presentViewSettings() {
        MossHaptics.tap()
        let nav = DatabaseSettingsSheetController(
            coordinator: coordinator,
            viewData: viewData,
            onMutated: { [weak self] in
                guard let self else { return }
                self.reloadDatabaseData(viewId: self.viewData.activeView.id)
            },
            onOpenSourcePage: { [weak self] pageId in
                self?.coordinator.openPage(pageId: pageId)
            }
        )
        if let sheet = nav.sheetPresentationController {
            sheet.detents = [.large()]
            sheet.prefersGrabberVisible = true
            sheet.preferredCornerRadius = 24
        }
        present(nav, animated: true)
    }

    private func presentPageActions() {
        MossHaptics.tap()
        let bc = payload.breadcrumb.map(\.title).joined(separator: " / ")
        let vc = PageActionsSheetViewController(
            page: page,
            breadcrumbText: bc,
            isFavorite: isFavorite,
            isLocked: isLocked,
            wordCount: viewData.totalCount,
            commentCount: payload.commentCount
        )
        vc.onFontChanged = { [weak self] font in
            guard let self else { return }
            if let updated = try? self.coordinator.bridge.updatePage(pageId: self.page.id, font: font) {
                self.page = updated
                self.titleLabel.font = MossTheme.pageFont(font, size: 30, weight: .bold, smallText: updated.settings.smallText)
            }
        }
        vc.onSmallTextChanged = { [weak self] small in
            guard let self else { return }
            if let updated = try? self.coordinator.bridge.updatePage(pageId: self.page.id, smallText: small) {
                self.page = updated
                self.titleLabel.font = MossTheme.pageFont(updated.settings.font, size: 30, weight: .bold, smallText: small)
            }
        }
        vc.onToggleFavorite = { [weak self] in
            guard let self else { return }
            self.isFavorite = (try? self.coordinator.bridge.toggleFavorite(workspaceId: self.page.workspaceId, pageId: self.page.id)) ?? self.isFavorite
            self.coordinator.notifyDataChanged()
        }
        vc.onShare = { [weak self] in self?.shareDatabaseSummary() }
        vc.onMoveToTrash = { [weak self] in
            guard let self else { return }
            try? self.coordinator.bridge.deletePage(pageId: self.page.id)
            self.coordinator.notifyDataChanged()
            self.navigationController?.popViewController(animated: true)
        }
        vc.onExportMarkdown = { [weak self] in self?.shareDatabaseSummary() }

        if let sheet = vc.sheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
            sheet.preferredCornerRadius = 24
        }
        present(vc, animated: true)
    }

    private func shareDatabaseSummary() {
        let lines = ["# \(page.displayTitle)", ""] + viewData.records.map { "- \($0.displayTitle)" }
        let vc = UIActivityViewController(activityItems: [lines.joined(separator: "\n")], applicationActivities: nil)
        present(vc, animated: true)
    }
}

private final class ViewSwitcherPillButton: UIControl {
    private let iconView = UIImageView()
    private let titleLabel = UILabel()
    private let chevronView = UIImageView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = MossTheme.card
        layer.cornerCurve = .continuous
        isAccessibilityElement = true
        accessibilityTraits = .button

        iconView.contentMode = .scaleAspectFit
        iconView.tintColor = MossTheme.ink
        iconView.translatesAutoresizingMaskIntoConstraints = false

        titleLabel.font = MossTheme.uiFont(size: 13.5, weight: .semibold)
        titleLabel.textColor = MossTheme.ink
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.setContentCompressionResistancePriority(.required, for: .horizontal)

        chevronView.image = MossIcons.phosphor("caret-down", size: 12)
        chevronView.contentMode = .scaleAspectFit
        chevronView.tintColor = MossTheme.secondaryInk
        chevronView.translatesAutoresizingMaskIntoConstraints = false

        let stack = UIStackView(arrangedSubviews: [iconView, titleLabel, chevronView])
        stack.axis = .horizontal
        stack.alignment = .center
        stack.spacing = 6
        stack.setCustomSpacing(5, after: titleLabel)
        stack.isUserInteractionEnabled = false
        stack.translatesAutoresizingMaskIntoConstraints = false

        addSubview(stack)
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 32),
            iconView.widthAnchor.constraint(equalToConstant: 15),
            iconView.heightAnchor.constraint(equalToConstant: 15),
            chevronView.widthAnchor.constraint(equalToConstant: 12),
            chevronView.heightAnchor.constraint(equalToConstant: 12),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 11),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -10),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor)
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func layoutSubviews() {
        super.layoutSubviews()
        layer.cornerRadius = bounds.height / 2
    }

    override var isHighlighted: Bool {
        didSet {
            alpha = isHighlighted ? 0.65 : 1.0
        }
    }

    func configure(icon: UIImage, title: String) {
        iconView.image = icon
        titleLabel.text = title
        accessibilityLabel = title
    }
}
