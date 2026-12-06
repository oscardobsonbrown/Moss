import PhotosUI
import UIKit
import UniformTypeIdentifiers

/// Local Moss Settings screen (matching the recording's clean dark/light push layout
/// with all cloud, billing, account, SAML, and team-admin items removed).
public final class SettingsViewController: UIViewController, UIDocumentPickerDelegate, PHPickerViewControllerDelegate {
    private let coordinator: MossAppCoordinator
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private var prefs: MobilePrefs?
    private var homeSnapshot: HomeSnapshot?

    public init(coordinator: MossAppCoordinator) {
        self.coordinator = coordinator
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.canvas
        prefs = try? coordinator.bridge.mobilePrefs()
        homeSnapshot = try? coordinator.bridge.homeSnapshot(workspaceId: coordinator.activeWorkspaceId)
        setupHeaderAndTable()
    }

    private func setupHeaderAndTable() {
        let topBar = UIView()
        topBar.translatesAutoresizingMaskIntoConstraints = false
        topBar.backgroundColor = MossTheme.canvas

        let backBtn = UIButton(type: .system)
        backBtn.translatesAutoresizingMaskIntoConstraints = false
        backBtn.setImage(MossIcons.phosphor("caret-left", size: 20), for: .normal)
        backBtn.tintColor = MossTheme.ink
        backBtn.addAction(UIAction { [weak self] _ in
            self?.navigationController?.popViewController(animated: true)
        }, for: .touchUpInside)

        let titleLbl = UILabel()
        titleLbl.translatesAutoresizingMaskIntoConstraints = false
        titleLbl.text = "Settings"
        titleLbl.font = MossTheme.uiFont(size: 17, weight: .semibold)
        titleLbl.textColor = MossTheme.ink

        let sep = UIView()
        sep.translatesAutoresizingMaskIntoConstraints = false
        sep.backgroundColor = MossTheme.hairline

        topBar.addSubview(backBtn)
        topBar.addSubview(titleLbl)
        topBar.addSubview(sep)

        tableView.translatesAutoresizingMaskIntoConstraints = false
        tableView.backgroundColor = MossTheme.canvas
        tableView.separatorColor = MossTheme.hairline
        tableView.dataSource = self
        tableView.delegate = self

        view.addSubview(topBar)
        view.addSubview(tableView)

        NSLayoutConstraint.activate([
            topBar.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            topBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            topBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            topBar.heightAnchor.constraint(equalToConstant: 48),

            backBtn.leadingAnchor.constraint(equalTo: topBar.leadingAnchor, constant: 10),
            backBtn.centerYAnchor.constraint(equalTo: topBar.centerYAnchor),
            backBtn.widthAnchor.constraint(equalToConstant: 40),
            backBtn.heightAnchor.constraint(equalToConstant: 40),

            titleLbl.centerXAnchor.constraint(equalTo: topBar.centerXAnchor),
            titleLbl.centerYAnchor.constraint(equalTo: topBar.centerYAnchor),

            sep.leadingAnchor.constraint(equalTo: topBar.leadingAnchor),
            sep.trailingAnchor.constraint(equalTo: topBar.trailingAnchor),
            sep.bottomAnchor.constraint(equalTo: topBar.bottomAnchor),
            sep.heightAnchor.constraint(equalToConstant: 1.0 / UIScreen.main.scale),

            tableView.topAnchor.constraint(equalTo: topBar.bottomAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    private func reloadPrefs() {
        prefs = try? coordinator.bridge.mobilePrefs()
        homeSnapshot = try? coordinator.bridge.homeSnapshot(workspaceId: coordinator.activeWorkspaceId)
        if let theme = prefs?.theme {
            MossTheme.applyThemePreference(theme, to: coordinator.window)
        }
        tableView.reloadData()
    }

    private func exportArchive() {
        guard let archive = try? coordinator.bridge.exportWorkspaceArchive(workspaceId: coordinator.activeWorkspaceId) else {
            return
        }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("workspace.moss")
        try? Data(archive.utf8).write(to: url)
        let vc = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        present(vc, animated: true)
    }

    private func importArchive() {
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.json, .data])
        picker.delegate = self
        present(picker, animated: true)
    }

    public func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let url = urls.first else { return }
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return }
        if let ws = try? coordinator.bridge.importWorkspaceArchive(text) {
            MossHaptics.success()
            coordinator.switchWorkspace(to: ws.id)
        }
    }

    private func presentWorkspaceIconPicker() {
        let wsName = homeSnapshot?.activeWorkspace.name ?? "Workspace"
        let sheet = UIAlertController(
            title: "Workspace icon",
            message: "Choose an emoji, monogram, or photo for \(wsName).",
            preferredStyle: .actionSheet
        )
        let presets: [(String, String)] = [
            ("🌍  Earth", "🌍"),
            ("🌿  Moss", "🌿"),
            ("⚡  Lightning", "⚡"),
            ("🚀  Rocket", "🚀"),
            ("✨  Sparkles", "✨"),
            ("M  Moss monogram", "M")
        ]
        for (label, value) in presets {
            sheet.addAction(UIAlertAction(title: label, style: .default) { [weak self] _ in
                self?.saveWorkspaceIcon(value)
            })
        }
        sheet.addAction(UIAlertAction(title: "Custom emoji or letter…", style: .default) { [weak self] _ in
            self?.promptCustomWorkspaceIcon()
        })
        sheet.addAction(UIAlertAction(title: "Choose photo…", style: .default) { [weak self] _ in
            self?.presentWorkspacePhotoPicker()
        })
        sheet.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        present(sheet, animated: true)
    }

    private func promptCustomWorkspaceIcon() {
        let alert = UIAlertController(
            title: "Custom workspace icon",
            message: "Enter any emoji or single letter.",
            preferredStyle: .alert
        )
        alert.addTextField { tf in
            let current = self.homeSnapshot?.activeWorkspace.icon ?? "M"
            tf.text = current.hasPrefix("photo:") ? "" : current
            tf.placeholder = "🌍 or M"
        }
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        alert.addAction(UIAlertAction(title: "Save", style: .default) { [weak self] _ in
            let raw = alert.textFields?.first?.text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            guard let firstChar = raw.first else { return }
            self?.saveWorkspaceIcon(String(firstChar))
        })
        present(alert, animated: true)
    }

    private func presentWorkspacePhotoPicker() {
        var config = PHPickerConfiguration()
        config.filter = .images
        config.selectionLimit = 1
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = self
        present(picker, animated: true)
    }

    public func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        guard let provider = results.first?.itemProvider, provider.canLoadObject(ofClass: UIImage.self) else { return }
        provider.loadObject(ofClass: UIImage.self) { [weak self] obj, _ in
            guard let image = obj as? UIImage, let data = image.jpegData(compressionQuality: 0.85) else { return }
            DispatchQueue.main.async {
                guard let self else { return }
                let dir = self.coordinator.bridge.dataDirectory.appendingPathComponent("workspace_icons", isDirectory: true)
                try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                let fileName = "\(self.coordinator.activeWorkspaceId)-\(Int(Date().timeIntervalSince1970)).jpg"
                let fileURL = dir.appendingPathComponent(fileName)
                try? data.write(to: fileURL)
                self.saveWorkspaceIcon("photo:\(fileName)")
            }
        }
    }

    private func saveWorkspaceIcon(_ icon: String) {
        _ = try? coordinator.bridge.updateWorkspace(workspaceId: coordinator.activeWorkspaceId, icon: icon)
        MossHaptics.success()
        coordinator.notifyDataChanged()
        reloadPrefs()
    }

    private func makeIconPreviewView(for icon: String) -> UIView {
        let holder = UIView(frame: CGRect(x: 0, y: 0, width: 34, height: 34))
        holder.backgroundColor = MossTheme.elevated
        holder.layer.cornerRadius = 17
        holder.clipsToBounds = true

        if icon.hasPrefix("photo:") {
            let fileName = String(icon.dropFirst("photo:".count))
            let url = coordinator.bridge.dataDirectory
                .appendingPathComponent("workspace_icons", isDirectory: true)
                .appendingPathComponent(fileName)
            if let img = UIImage(contentsOfFile: url.path) {
                let iv = UIImageView(image: img)
                iv.frame = holder.bounds
                iv.contentMode = .scaleAspectFill
                holder.addSubview(iv)
                return holder
            }
        }
        let lbl = UILabel(frame: holder.bounds)
        let text = icon.isEmpty ? "M" : icon
        lbl.text = text
        lbl.textAlignment = .center
        lbl.textColor = MossTheme.ink
        lbl.font = text.count == 1 && text.unicodeScalars.first?.isASCII == true
            ? MossTheme.pageFont(.serif, size: 16, weight: .bold)
            : MossTheme.uiFont(size: 19)
        holder.addSubview(lbl)
        return holder
    }
}

extension SettingsViewController: UITableViewDataSource, UITableViewDelegate {
    private var sidebarSectionEntries: [(key: String, title: String)] {
        var list: [(String, String)] = [
            ("recents", "Recents"),
            ("favorites", "Favourites")
        ]
        if let custom = homeSnapshot?.customSections {
            for cs in custom {
                list.append(("custom:\(cs.id)", cs.name))
            }
        }
        list.append(("private", "Private"))
        return list
    }

    public func numberOfSections(in tableView: UITableView) -> Int { 4 }

    public func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        switch section {
        case 0: "Preferences"
        case 1: "Sidebar Sections"
        case 2: "Local Notifications"
        default: "Local Storage & Portability"
        }
    }

    public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        switch section {
        case 0: 3
        case 1: sidebarSectionEntries.count
        case 2: 2
        default: 3
        }
    }

    public func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        cell.backgroundColor = MossTheme.surface
        cell.textLabel?.font = MossTheme.uiFont(size: 15.5, weight: .medium)
        cell.textLabel?.textColor = MossTheme.ink
        cell.detailTextLabel?.font = MossTheme.uiFont(size: 13)
        cell.detailTextLabel?.textColor = MossTheme.secondaryInk
        cell.selectionStyle = .none

        let p = prefs ?? MobilePrefs(
            activeWorkspaceId: nil,
            theme: "system",
            startWeekOnMonday: true,
            reminderNotifications: true,
            commentNotifications: true,
            people: []
        )

        switch (indexPath.section, indexPath.row) {
        case (0, 0):
            cell.textLabel?.text = "Workspace icon"
            cell.detailTextLabel?.text = "Shown in the top-left switcher button"
            cell.selectionStyle = .default
            let currentIcon = homeSnapshot?.activeWorkspace.icon ?? "M"
            cell.accessoryView = makeIconPreviewView(for: currentIcon)
        case (0, 1):
            cell.textLabel?.text = "Theme"
            cell.detailTextLabel?.text = "Choose appearance on this iPhone"
            let btn = UIButton(type: .system)
            var cfg = UIButton.Configuration.gray()
            cfg.cornerStyle = .medium
            let label = p.theme == "light" ? "Light" : (p.theme == "dark" ? "Dark" : "Use system setting")
            var attr = AttributedString(label)
            attr.font = MossTheme.uiFont(size: 13.5, weight: .medium)
            cfg.attributedTitle = attr
            cfg.baseForegroundColor = MossTheme.ink
            btn.configuration = cfg
            btn.showsMenuAsPrimaryAction = true
            btn.menu = UIMenu(children: [
                ("Use system setting", "system"),
                ("Light", "light"),
                ("Dark", "dark")
            ].map { title, key in
                UIAction(title: title, state: p.theme == key ? .on : .off) { [weak self] _ in
                    _ = try? self?.coordinator.bridge.updateMobilePrefs(theme: key)
                    self?.reloadPrefs()
                }
            })
            btn.sizeToFit()
            cell.accessoryView = btn
        case (0, 2):
            cell.textLabel?.text = "Start week on Monday"
            cell.detailTextLabel?.text = "Applies to Calendar and Timeline views"
            let toggle = UISwitch()
            toggle.onTintColor = MossTheme.accent
            toggle.isOn = p.startWeekOnMonday
            toggle.addAction(UIAction { [weak self] _ in
                _ = try? self?.coordinator.bridge.updateMobilePrefs(startWeekOnMonday: toggle.isOn)
                self?.reloadPrefs()
            }, for: .valueChanged)
            cell.accessoryView = toggle
        case (1, let row):
            let entry = sidebarSectionEntries[row]
            let hiddenSet = Set(homeSnapshot?.hiddenSections ?? [])
            cell.textLabel?.text = entry.title
            cell.detailTextLabel?.text = "Show on Home screen"
            let toggle = UISwitch()
            toggle.onTintColor = MossTheme.accent
            toggle.isOn = !hiddenSet.contains(entry.key)
            toggle.addAction(UIAction { [weak self] _ in
                guard let self else { return }
                try? self.coordinator.bridge.setSectionHidden(
                    workspaceId: self.coordinator.activeWorkspaceId,
                    section: entry.key,
                    hidden: !toggle.isOn
                )
                self.coordinator.notifyDataChanged()
                self.reloadPrefs()
            }, for: .valueChanged)
            cell.accessoryView = toggle
        case (2, 0):
            cell.textLabel?.text = "Date reminders"
            cell.detailTextLabel?.text = "Local notifications for database dates"
            let toggle = UISwitch()
            toggle.onTintColor = MossTheme.accent
            toggle.isOn = p.reminderNotifications
            toggle.addAction(UIAction { [weak self] _ in
                _ = try? self?.coordinator.bridge.updateMobilePrefs(reminderNotifications: toggle.isOn)
                self?.reloadPrefs()
            }, for: .valueChanged)
            cell.accessoryView = toggle
        case (2, 1):
            cell.textLabel?.text = "Local comments"
            cell.detailTextLabel?.text = "Show unresolved comment indicators"
            let toggle = UISwitch()
            toggle.onTintColor = MossTheme.accent
            toggle.isOn = p.commentNotifications
            toggle.addAction(UIAction { [weak self] _ in
                _ = try? self?.coordinator.bridge.updateMobilePrefs(commentNotifications: toggle.isOn)
                self?.reloadPrefs()
            }, for: .valueChanged)
            cell.accessoryView = toggle
        case (3, 0):
            cell.textLabel?.text = "Export .moss archive"
            cell.detailTextLabel?.text = "Lossless backup of this local workspace"
            cell.accessoryType = .disclosureIndicator
            cell.selectionStyle = .default
        case (3, 1):
            cell.textLabel?.text = "Import .moss archive"
            cell.detailTextLabel?.text = "Restore into a separate local workspace"
            cell.accessoryType = .disclosureIndicator
            cell.selectionStyle = .default
        default:
            cell.textLabel?.text = "Storage engine"
            cell.detailTextLabel?.text = "100% local moss-core SQLite + FTS5 on device"
        }

        return cell
    }

    public func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        if indexPath.section == 0 && indexPath.row == 0 {
            presentWorkspaceIconPicker()
        } else if indexPath.section == 3 && indexPath.row == 0 {
            exportArchive()
        } else if indexPath.section == 3 && indexPath.row == 1 {
            importArchive()
        }
    }
}
