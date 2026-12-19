import UIKit

public extension Notification.Name {
    static let mossDataDidChange = Notification.Name("app.moss.mobile.dataDidChange")
}

/// Hosts the custom-chrome UINavigationController with native interactive left-edge swipe-back
/// and the persistent bottom Liquid Glass floating bar.
public final class MossNavigationController: UINavigationController, UIGestureRecognizerDelegate, UINavigationControllerDelegate {
    public let bottomBar = MossBottomFloatingBar()
    private var bottomBarBottomConstraint: NSLayoutConstraint?
    private var isBottomBarHiddenForScroll = false
    private var isKeyboardVisible = false

    public override func viewDidLoad() {
        super.viewDidLoad()
        isNavigationBarHidden = true
        delegate = self
        interactivePopGestureRecognizer?.delegate = self
        view.backgroundColor = MossTheme.canvas

        bottomBar.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(bottomBar)
        let bottom = bottomBar.bottomAnchor.constraint(
            equalTo: view.safeAreaLayoutGuide.bottomAnchor,
            constant: -10
        )
        bottomBarBottomConstraint = bottom
        NSLayoutConstraint.activate([
            bottomBar.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            bottomBar.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            bottom
        ])

        NotificationCenter.default.addObserver(
            self,
            selector: #selector(handleKeyboardWillShow),
            name: UIResponder.keyboardWillShowNotification,
            object: nil
        )
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(handleKeyboardWillHide),
            name: UIResponder.keyboardWillHideNotification,
            object: nil
        )
    }

    public func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        if gestureRecognizer === interactivePopGestureRecognizer {
            return viewControllers.count > 1 && transitionCoordinator == nil
        }
        return true
    }

    public func navigationController(
        _ navigationController: UINavigationController,
        willShow viewController: UIViewController,
        animated: Bool
    ) {
        let isRoot = viewController is RootShellViewController
        let hideBar = viewController is SettingsViewController || viewController is PeopleViewController
        isBottomBarHiddenForScroll = false
        bottomBar.setMode(isPageMode: !isRoot, animated: animated)
        setBottomBarVisible(!hideBar && !isKeyboardVisible, animated: animated)
    }

    public func setBottomBarHiddenForScroll(_ hidden: Bool) {
        guard hidden != isBottomBarHiddenForScroll else { return }
        isBottomBarHiddenForScroll = hidden
        guard !isKeyboardVisible else { return }
        let isSettings = topViewController is SettingsViewController || topViewController is PeopleViewController
        setBottomBarVisible(!hidden && !isSettings, animated: true)
    }

    private func setBottomBarVisible(_ visible: Bool, animated: Bool) {
        let apply = {
            self.bottomBar.alpha = visible ? 1.0 : 0.0
            self.bottomBar.transform = visible ? .identity : CGAffineTransform(translationX: 0, y: 24)
            self.bottomBar.isUserInteractionEnabled = visible
        }
        if animated {
            MossMotion.spring(duration: 0.28, bounce: 0.08, animations: apply)
        } else {
            apply()
        }
    }

    @objc private func handleKeyboardWillShow() {
        isKeyboardVisible = true
        setBottomBarVisible(false, animated: true)
    }

    @objc private func handleKeyboardWillHide() {
        isKeyboardVisible = false
        let isSettings = topViewController is SettingsViewController || topViewController is PeopleViewController
        setBottomBarVisible(!isBottomBarHiddenForScroll && !isSettings, animated: true)
    }
}

public final class MossAppCoordinator {
    public let window: UIWindow
    public let bridge: MossBridge
    public let navigationController: MossNavigationController
    public private(set) var activeWorkspaceId: String = ""
    private var rootShell: RootShellViewController?
    private var syncPollTimer: Timer?
    private var lastObservedRemoteGen: UInt64 = 0

    public init(window: UIWindow, bridge: MossBridge = .shared) {
        self.window = window
        self.bridge = bridge
        self.navigationController = MossNavigationController()
    }

    public func start() {
        if let prefs = try? bridge.mobilePrefs() {
            MossTheme.applyThemePreference(prefs.theme, to: window)
            if let ws = prefs.activeWorkspaceId {
                activeWorkspaceId = ws
            }
        }
        if activeWorkspaceId.isEmpty, let snap = try? bridge.homeSnapshot() {
            activeWorkspaceId = snap.activeWorkspace.id
        }

        let shell = RootShellViewController(coordinator: self)
        self.rootShell = shell
        navigationController.setViewControllers([shell], animated: false)
        navigationController.bottomBar.onHomeTapped = { [weak self] in
            self?.popToHome()
        }
        navigationController.bottomBar.onSearchTapped = { [weak self] in
            self?.presentSearch()
        }
        navigationController.bottomBar.onComposeTapped = { [weak self] in
            self?.composeNewPage()
        }
        window.rootViewController = navigationController
        startSyncObserver()
        applyLaunchRouteIfRequested()
    }

    public func handleSceneWillEnterForeground() {
        if let st = try? bridge.syncStatus(), st.enabled {
            _ = try? bridge.syncNow()
            pollRemoteSyncUpdates()
        }
    }

    public func startSyncObserver() {
        syncPollTimer?.invalidate()
        if let st = try? bridge.syncStatus() {
            lastObservedRemoteGen = st.remoteCommitGen
        }
        syncPollTimer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.pollRemoteSyncUpdates()
            }
        }
    }

    private func pollRemoteSyncUpdates() {
        guard let st = try? bridge.syncStatus(), st.enabled else { return }
        if st.remoteCommitGen != lastObservedRemoteGen {
            lastObservedRemoteGen = st.remoteCommitGen
            if let snap = try? bridge.homeSnapshot(workspaceId: activeWorkspaceId) {
                activeWorkspaceId = snap.activeWorkspace.id
            }
            notifyDataChanged()
        }
    }

    private func applyLaunchRouteIfRequested() {
        let args = ProcessInfo.processInfo.arguments
        guard let idx = args.firstIndex(of: "-mossScreen"), idx + 1 < args.count else { return }
        let route = args[idx + 1]
        guard let snap = try? bridge.homeSnapshot(workspaceId: activeWorkspaceId) else { return }
        let allPages = snap.recents.map(\.page) + snap.privatePages.map(\.page)

        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
            guard let self else { return }
            switch route {
            case "meetings":
                self.rootShell?.selectTab(1, animated: false)
            case "fieldform":
                if let p = allPages.first(where: { $0.title == "Fieldform" }) {
                    self.openPage(pageId: p.id, animated: false)
                }
            case "hypra":
                if let p = allPages.first(where: { $0.title == "HYPRA" }) {
                    self.openPage(pageId: p.id, animated: false)
                }
            case "engineering":
                if let p = allPages.first(where: { $0.title == "Engineering Notes" }) {
                    self.openPage(pageId: p.id, animated: false)
                }
            case "settings":
                self.pushSettings()
            case "search":
                self.presentSearch()
            case "record":
                if let w = allPages.first(where: { $0.title == "Wishlist" }),
                   let opened = try? self.bridge.openPage(pageId: w.id, recordVisit: false),
                   let rec = opened.databaseView?.records.first(where: { $0.title.contains("Running Shoes") }) ?? opened.databaseView?.records.first
                {
                    self.openPage(pageId: w.id, animated: false)
                    self.openRecord(recordId: rec.id, animated: false)
                }
            default:
                if route.hasPrefix("wishlist_"),
                   let w = allPages.first(where: { $0.title == "Wishlist" }),
                   let opened = try? self.bridge.openPage(pageId: w.id, recordVisit: false),
                   let db = opened.databaseView?.database
                {
                    let kindStr = String(route.dropFirst("wishlist_".count))
                    let vid = db.views.first(where: { $0.kind.rawValue == kindStr })?.id
                    self.openPage(pageId: w.id, viewId: vid, animated: false)
                }
            }
        }
    }

    public func switchWorkspace(to workspaceId: String) {
        activeWorkspaceId = workspaceId
        _ = try? bridge.updateMobilePrefs(activeWorkspaceId: workspaceId)
        navigationController.popToRootViewController(animated: true)
        notifyDataChanged()
    }

    public func popToHome() {
        MossHaptics.tap()
        navigationController.popToRootViewController(animated: true)
        rootShell?.selectTab(0, animated: true)
    }

    public func openPage(pageId: String, viewId: String? = nil, focusTitle: Bool = false, animated: Bool = true) {
        guard let payload = try? bridge.openPage(pageId: pageId, viewId: viewId, recordVisit: true) else {
            return
        }
        notifyDataChanged()
        switch payload.page.kind {
        case .database:
            let vc = DatabaseViewController(coordinator: self, payload: payload)
            navigationController.pushViewController(vc, animated: animated)
        case .record:
            let vc = RecordPageViewController(coordinator: self, payload: payload, focusTitleOnAppear: focusTitle)
            navigationController.pushViewController(vc, animated: animated)
        case .document:
            let vc = PageViewController(coordinator: self, payload: payload, focusTitleOnAppear: focusTitle)
            navigationController.pushViewController(vc, animated: animated)
        }
    }

    public func openRecord(recordId: String, focusTitle: Bool = false, animated: Bool = true) {
        guard let page = try? bridge.ensureRecordPage(recordId: recordId) else { return }
        openPage(pageId: page.id, focusTitle: focusTitle, animated: animated)
    }

    public func composeNewPage(parentId: String? = nil, kind: PageKind = .document) {
        MossHaptics.tap()
        guard !activeWorkspaceId.isEmpty else { return }
        guard let page = try? bridge.createPage(
            workspaceId: activeWorkspaceId,
            parentId: parentId,
            title: "",
            icon: "",
            kind: kind
        ) else { return }
        openPage(pageId: page.id, focusTitle: true)
    }

    public func presentSearch() {
        MossHaptics.tap()
        let vc = SearchSheetViewController(coordinator: self)
        let nav = UINavigationController(rootViewController: vc)
        nav.isNavigationBarHidden = true
        if let sheet = nav.sheetPresentationController {
            sheet.detents = [.large()]
            sheet.prefersGrabberVisible = true
            sheet.preferredCornerRadius = 28
        }
        navigationController.present(nav, animated: true)
    }

    public func pushSettings() {
        MossHaptics.tap()
        let vc = SettingsViewController(coordinator: self)
        navigationController.pushViewController(vc, animated: true)
    }

    public func pushPeople() {
        MossHaptics.tap()
        let vc = PeopleViewController(coordinator: self)
        navigationController.pushViewController(vc, animated: true)
    }

    public func presentTrash() {
        MossHaptics.tap()
        let vc = TrashSheetViewController(coordinator: self)
        if let sheet = vc.sheetPresentationController {
            sheet.detents = [.large()]
            sheet.prefersGrabberVisible = true
            sheet.preferredCornerRadius = 28
        }
        navigationController.present(vc, animated: true)
    }

    public func notifyDataChanged() {
        NotificationCenter.default.post(name: .mossDataDidChange, object: nil)
    }
}
