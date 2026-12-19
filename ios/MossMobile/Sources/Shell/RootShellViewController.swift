import UIKit

/// Root shell hosting the top iOS 26 Liquid Glass workspace button, continuous morphing
/// `Home ↔ Meetings` tab pill, and horizontal paging scroll view.
public final class RootShellViewController: UIViewController, UIScrollViewDelegate {
    private let coordinator: MossAppCoordinator
    private let homeVC: HomeViewController
    private let meetingsVC: MeetingsShellViewController

    private let pagerScrollView = UIScrollView()
    private let topBarContainer = UIView()
    private let workspaceButton = UIButton(type: .system)
    private let tabContainer = UIView()

    private let homeTabView = MorphingTabPill(iconName: "house", title: "Home")
    private let meetingsTabView = MorphingTabPill(iconName: "clock", title: "Meetings")
    private var homeWidthConstraint: NSLayoutConstraint?
    private var meetingsWidthConstraint: NSLayoutConstraint?

    private var activeTabIndex: Int = 0
    private var lastHapticTab: Int = 0
    private var workspaces: [Workspace] = []
    private var activeWorkspace: Workspace?

    public init(coordinator: MossAppCoordinator) {
        self.coordinator = coordinator
        self.homeVC = HomeViewController(coordinator: coordinator)
        self.meetingsVC = MeetingsShellViewController()
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.canvas
        setupPager()
        setupTopChrome()
        reloadWorkspaceMenu()

        NotificationCenter.default.addObserver(
            self,
            selector: #selector(handleDataChanged),
            name: .mossDataDidChange,
            object: nil
        )
    }

    public override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let width = pagerScrollView.bounds.width
        let height = pagerScrollView.bounds.height
        guard width > 0, height > 0 else { return }
        let targetSize = CGSize(width: width * 2, height: height)
        if pagerScrollView.contentSize != targetSize {
            pagerScrollView.contentSize = targetSize
            homeVC.view.frame = CGRect(x: 0, y: 0, width: width, height: height)
            meetingsVC.view.frame = CGRect(x: width, y: 0, width: width, height: height)
            pagerScrollView.contentOffset.x = CGFloat(activeTabIndex) * width
        }
    }

    private func setupPager() {
        pagerScrollView.translatesAutoresizingMaskIntoConstraints = false
        pagerScrollView.isPagingEnabled = true
        pagerScrollView.showsHorizontalScrollIndicator = false
        pagerScrollView.showsVerticalScrollIndicator = false
        pagerScrollView.bounces = true
        pagerScrollView.delegate = self
        pagerScrollView.contentInsetAdjustmentBehavior = .never
        view.addSubview(pagerScrollView)

        NSLayoutConstraint.activate([
            pagerScrollView.topAnchor.constraint(equalTo: view.topAnchor),
            pagerScrollView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            pagerScrollView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            pagerScrollView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])

        addChild(homeVC)
        pagerScrollView.addSubview(homeVC.view)
        homeVC.didMove(toParent: self)

        addChild(meetingsVC)
        pagerScrollView.addSubview(meetingsVC.view)
        meetingsVC.didMove(toParent: self)
    }

    private func setupTopChrome() {
        topBarContainer.translatesAutoresizingMaskIntoConstraints = false
        topBarContainer.backgroundColor = .clear
        view.addSubview(topBarContainer)

        var wsConfig = UIButton.Configuration.glass()
        wsConfig.cornerStyle = .capsule
        wsConfig.baseForegroundColor = MossTheme.ink
        wsConfig.contentInsets = .zero
        var titleAttr = AttributedString("M")
        titleAttr.font = MossTheme.pageFont(.serif, size: 17, weight: .bold)
        wsConfig.attributedTitle = titleAttr
        workspaceButton.configuration = wsConfig
        workspaceButton.showsMenuAsPrimaryAction = true
        workspaceButton.translatesAutoresizingMaskIntoConstraints = false
        workspaceButton.accessibilityLabel = "Workspace menu"
        workspaceButton.accessibilityIdentifier = "moss.top.workspace"

        tabContainer.translatesAutoresizingMaskIntoConstraints = false
        tabContainer.backgroundColor = .clear
        homeTabView.translatesAutoresizingMaskIntoConstraints = false
        meetingsTabView.translatesAutoresizingMaskIntoConstraints = false
        homeTabView.accessibilityIdentifier = "moss.tab.home"
        meetingsTabView.accessibilityIdentifier = "moss.tab.meetings"

        homeTabView.onTap = { [weak self] in self?.selectTab(0, animated: true) }
        meetingsTabView.onTap = { [weak self] in self?.selectTab(1, animated: true) }

        tabContainer.addSubview(homeTabView)
        tabContainer.addSubview(meetingsTabView)

        let homeW = homeTabView.widthAnchor.constraint(equalToConstant: homeTabView.expandedWidth)
        let meetW = meetingsTabView.widthAnchor.constraint(equalToConstant: meetingsTabView.collapsedWidth)
        self.homeWidthConstraint = homeW
        self.meetingsWidthConstraint = meetW

        NSLayoutConstraint.activate([
            homeTabView.leadingAnchor.constraint(equalTo: tabContainer.leadingAnchor),
            homeTabView.topAnchor.constraint(equalTo: tabContainer.topAnchor),
            homeTabView.bottomAnchor.constraint(equalTo: tabContainer.bottomAnchor),
            homeTabView.heightAnchor.constraint(equalToConstant: 42),
            homeW,

            meetingsTabView.leadingAnchor.constraint(equalTo: homeTabView.trailingAnchor, constant: 8),
            meetingsTabView.trailingAnchor.constraint(equalTo: tabContainer.trailingAnchor),
            meetingsTabView.topAnchor.constraint(equalTo: tabContainer.topAnchor),
            meetingsTabView.bottomAnchor.constraint(equalTo: tabContainer.bottomAnchor),
            meetingsTabView.heightAnchor.constraint(equalToConstant: 42),
            meetW
        ])

        topBarContainer.addSubview(workspaceButton)
        topBarContainer.addSubview(tabContainer)

        NSLayoutConstraint.activate([
            topBarContainer.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 6),
            topBarContainer.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            topBarContainer.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),

            workspaceButton.leadingAnchor.constraint(equalTo: topBarContainer.leadingAnchor),
            workspaceButton.topAnchor.constraint(equalTo: topBarContainer.topAnchor),
            workspaceButton.bottomAnchor.constraint(equalTo: topBarContainer.bottomAnchor),
            workspaceButton.widthAnchor.constraint(equalToConstant: 42),
            workspaceButton.heightAnchor.constraint(equalToConstant: 42),

            tabContainer.leadingAnchor.constraint(equalTo: workspaceButton.trailingAnchor, constant: 10),
            tabContainer.trailingAnchor.constraint(lessThanOrEqualTo: topBarContainer.trailingAnchor),
            tabContainer.centerYAnchor.constraint(equalTo: workspaceButton.centerYAnchor)
        ])

        applyTabProgress(0)

        homeVC.scrollView.topEdgeEffect.isHidden = false
        homeVC.scrollView.topEdgeEffect.style = .soft
        let edgeInteraction = UIScrollEdgeElementContainerInteraction()
        edgeInteraction.scrollView = homeVC.scrollView
        edgeInteraction.edge = .top
        topBarContainer.addInteraction(edgeInteraction)
    }

    public func selectTab(_ index: Int, animated: Bool) {
        let clamped = max(0, min(1, index))
        activeTabIndex = clamped
        lastHapticTab = clamped
        MossHaptics.tick()
        let x = CGFloat(clamped) * pagerScrollView.bounds.width
        let shouldAnimate = animated && !UIAccessibility.isReduceMotionEnabled
        pagerScrollView.setContentOffset(CGPoint(x: x, y: 0), animated: shouldAnimate)
        if !shouldAnimate {
            applyTabProgress(CGFloat(clamped))
        }
    }

    public func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let width = scrollView.bounds.width
        guard width > 0 else { return }
        let progress = max(0, min(1, scrollView.contentOffset.x / width))
        applyTabProgress(progress)
        let nearest = Int(progress.rounded())
        if nearest != lastHapticTab {
            lastHapticTab = nearest
            activeTabIndex = nearest
            MossHaptics.tick()
        }
    }

    private func applyTabProgress(_ progress: CGFloat) {
        let homeFocus = 1.0 - progress
        let meetingsFocus = progress
        UIView.performWithoutAnimation {
            homeWidthConstraint?.constant = homeTabView.width(for: homeFocus)
            meetingsWidthConstraint?.constant = meetingsTabView.width(for: meetingsFocus)
            homeTabView.setFocus(homeFocus)
            meetingsTabView.setFocus(meetingsFocus)
            tabContainer.layoutIfNeeded()
        }
    }

    @objc private func handleDataChanged() {
        reloadWorkspaceMenu()
    }

    private func reloadWorkspaceMenu() {
        guard let snap = try? coordinator.bridge.homeSnapshot(workspaceId: coordinator.activeWorkspaceId) else {
            return
        }
        workspaces = snap.workspaces
        activeWorkspace = snap.activeWorkspace

        let iconText = snap.activeWorkspace.icon.isEmpty ? "M" : snap.activeWorkspace.icon
        var config = workspaceButton.configuration ?? UIButton.Configuration.glass()
        config.cornerStyle = .capsule
        config.contentInsets = .zero
        if iconText.hasPrefix("photo:") {
            let fileName = String(iconText.dropFirst("photo:".count))
            let url = coordinator.bridge.dataDirectory
                .appendingPathComponent("workspace_icons", isDirectory: true)
                .appendingPathComponent(fileName)
            if let img = UIImage(contentsOfFile: url.path) {
                config.attributedTitle = nil
                config.image = Self.makeCircularAvatar(from: img, diameter: 30)
            } else {
                var titleAttr = AttributedString("M")
                titleAttr.font = MossTheme.pageFont(.serif, size: 17, weight: .bold)
                config.image = nil
                config.attributedTitle = titleAttr
            }
        } else {
            config.image = nil
            var titleAttr = AttributedString(iconText)
            titleAttr.font = iconText.count == 1 && iconText.unicodeScalars.first?.isASCII == true
                ? MossTheme.pageFont(.serif, size: 17, weight: .bold)
                : MossTheme.uiFont(size: 20)
            config.attributedTitle = titleAttr
        }
        workspaceButton.configuration = config

        let switchChildren: [UIAction] = workspaces.map { ws in
            let isCurrent = ws.id == snap.activeWorkspace.id
            return UIAction(
                title: ws.name,
                subtitle: isCurrent ? "Active workspace" : nil,
                state: isCurrent ? .on : .off
            ) { [weak self] _ in
                self?.coordinator.switchWorkspace(to: ws.id)
            }
        } + [
            UIAction(
                title: "New Workspace…",
                image: MossIcons.phosphor("plus", size: 16)
            ) { [weak self] _ in
                self?.promptNewWorkspace()
            }
        ]

        let switchMenu = UIMenu(
            title: "Switch Workspace",
            image: MossIcons.phosphor("arrows-left-right", size: 16),
            children: switchChildren
        )

        let settingsAction = UIAction(
            title: "Settings",
            image: MossIcons.phosphor("gear-six", size: 16)
        ) { [weak self] _ in
            self?.coordinator.pushSettings()
        }

        let peopleAction = UIAction(
            title: "People",
            image: MossIcons.phosphor("user", size: 16)
        ) { [weak self] _ in
            self?.coordinator.pushPeople()
        }

        let trashAction = UIAction(
            title: "Trash",
            image: MossIcons.phosphor("trash", size: 16)
        ) { [weak self] _ in
            self?.coordinator.presentTrash()
        }

        let exportAction = UIAction(
            title: "Export .moss Archive",
            image: MossIcons.phosphor("arrow-up-right", size: 16)
        ) { [weak self] _ in
            self?.exportArchive()
        }

        let hiddenSet = Set(snap.hiddenSections)
        var sectionEntries: [(String, String)] = []
        if !snap.recents.isEmpty { sectionEntries.append(("recents", "Recents")) }
        if !snap.favorites.isEmpty { sectionEntries.append(("favorites", "Favourites")) }
        for cs in snap.customSections { sectionEntries.append(("custom:\(cs.id)", cs.name)) }
        sectionEntries.append(("private", "Private"))

        let sectionsMenu = UIMenu(
            title: "Sidebar sections",
            image: MossIcons.phosphor("eye", size: 16),
            children: sectionEntries.map { key, title in
                let isVisible = !hiddenSet.contains(key)
                return UIAction(title: title, state: isVisible ? .on : .off) { [weak self] _ in
                    MossHaptics.tick()
                    try? self?.coordinator.bridge.setSectionHidden(
                        workspaceId: snap.activeWorkspace.id,
                        section: key,
                        hidden: isVisible
                    )
                    self?.coordinator.notifyDataChanged()
                }
            }
        )

        workspaceButton.menu = UIMenu(
            title: snap.activeWorkspace.name,
            children: [
                switchMenu,
                sectionsMenu,
                UIMenu(options: .displayInline, children: [settingsAction, peopleAction, trashAction]),
                UIMenu(options: .displayInline, children: [exportAction])
            ]
        )
    }

    private func promptNewWorkspace() {
        let alert = UIAlertController(title: "New Workspace", message: "Create a local workspace stored on this iPhone.", preferredStyle: .alert)
        alert.addTextField { tf in
            tf.placeholder = "Workspace name"
            tf.autocapitalizationType = .words
        }
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        alert.addAction(UIAlertAction(title: "Create", style: .default) { [weak self] _ in
            guard let self, let name = alert.textFields?.first?.text, !name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
            if let ws = try? self.coordinator.bridge.createWorkspace(name: name) {
                self.coordinator.switchWorkspace(to: ws.id)
            }
        })
        present(alert, animated: true)
    }

    private func exportArchive() {
        guard let ws = activeWorkspace,
              let archive = try? coordinator.bridge.exportWorkspaceArchive(workspaceId: ws.id)
        else { return }
        let safeName = ws.name.replacingOccurrences(of: " ", with: "-")
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(safeName).moss")
        try? Data(archive.utf8).write(to: url)
        let activity = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        present(activity, animated: true)
    }

    private static func makeCircularAvatar(from image: UIImage, diameter: CGFloat) -> UIImage {
        let size = CGSize(width: diameter, height: diameter)
        let renderer = UIGraphicsImageRenderer(size: size)
        return renderer.image { _ in
            UIBezierPath(ovalIn: CGRect(origin: .zero, size: size)).addClip()
            let scale = max(size.width / max(1, image.size.width), size.height / max(1, image.size.height))
            let drawW = image.size.width * scale
            let drawH = image.size.height * scale
            image.draw(in: CGRect(
                x: (size.width - drawW) / 2,
                y: (size.height - drawH) / 2,
                width: drawW,
                height: drawH
            ))
        }.withRenderingMode(.alwaysOriginal)
    }
}

/// Flat matte pill inside the top tab bar that smoothly morphs between
/// collapsed icon capsule and expanded active capsule (`icon + title`).
private final class MorphingTabPill: UIView {
    var onTap: (() -> Void)?

    let collapsedWidth: CGFloat = 50
    let expandedWidth: CGFloat

    private let fillView = UIView()
    private let iconView = UIImageView()
    private let titleLabel = UILabel()
    private var iconLeadingConstraint: NSLayoutConstraint?
    private var currentFocus: CGFloat = 0

    init(iconName: String, title: String) {
        let font = MossTheme.uiFont(size: 15, weight: .medium)
        let textWidth = ceil((title as NSString).size(withAttributes: [.font: font]).width)
        self.expandedWidth = 18 + 18 + 8 + textWidth + 20
        super.init(frame: .zero)

        fillView.translatesAutoresizingMaskIntoConstraints = false
        fillView.layer.cornerRadius = 21
        fillView.layer.cornerCurve = .continuous
        fillView.clipsToBounds = true
        addSubview(fillView)
        NSLayoutConstraint.activate([
            fillView.topAnchor.constraint(equalTo: topAnchor),
            fillView.bottomAnchor.constraint(equalTo: bottomAnchor),
            fillView.leadingAnchor.constraint(equalTo: leadingAnchor),
            fillView.trailingAnchor.constraint(equalTo: trailingAnchor)
        ])

        iconView.image = MossIcons.phosphor(iconName, size: 18)
        iconView.contentMode = .scaleAspectFit
        iconView.translatesAutoresizingMaskIntoConstraints = false

        titleLabel.text = title
        titleLabel.font = font
        titleLabel.textColor = MossTheme.ink
        titleLabel.lineBreakMode = .byClipping
        titleLabel.translatesAutoresizingMaskIntoConstraints = false

        fillView.addSubview(iconView)
        fillView.addSubview(titleLabel)

        let iconLeading = iconView.leadingAnchor.constraint(equalTo: fillView.leadingAnchor, constant: 16)
        iconLeadingConstraint = iconLeading

        NSLayoutConstraint.activate([
            iconLeading,
            iconView.centerYAnchor.constraint(equalTo: fillView.centerYAnchor),
            iconView.widthAnchor.constraint(equalToConstant: 18),
            iconView.heightAnchor.constraint(equalToConstant: 18),

            titleLabel.leadingAnchor.constraint(equalTo: iconView.trailingAnchor, constant: 8),
            titleLabel.centerYAnchor.constraint(equalTo: fillView.centerYAnchor)
        ])

        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: MorphingTabPill, _) in
            self.updateFillColor()
        }

        let tap = UITapGestureRecognizer(target: self, action: #selector(handleTap))
        addGestureRecognizer(tap)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func width(for focus: CGFloat) -> CGFloat {
        collapsedWidth + (expandedWidth - collapsedWidth) * focus
    }

    func setFocus(_ focus: CGFloat) {
        let clamped = max(0, min(1, focus))
        currentFocus = clamped
        titleLabel.alpha = max(0, (clamped - 0.35) / 0.65)
        iconView.tintColor = clamped > 0.5 ? MossTheme.ink : MossTheme.secondaryInk
        iconLeadingConstraint?.constant = 16 + 2 * clamped
        updateFillColor()
    }

    private func updateFillColor() {
        let isDark = traitCollection.userInterfaceStyle == .dark
        let inactive: CGFloat = isDark ? (0x24 / 255.0) : (0xF2 / 255.0)
        let active: CGFloat = isDark ? (0x2F / 255.0) : (0xE7 / 255.0)
        let gray = inactive + (active - inactive) * currentFocus
        fillView.backgroundColor = UIColor(white: gray, alpha: 1.0)
    }

    @objc private func handleTap() {
        onTap?()
    }
}
