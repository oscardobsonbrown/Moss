import UIKit

/// Floating Liquid Glass bottom bar:
/// - Root state: [ 🔍 Search workspace… ] + [ 📝 ]
/// - Inside a page: [ 🏠 ] + [ 🔍 Search or jump… ] + [ 📝 ]
public final class MossBottomFloatingBar: UIView {
    public var onHomeTapped: (() -> Void)?
    public var onSearchTapped: (() -> Void)?
    public var onComposeTapped: (() -> Void)?

    private let containerView = MossGlass.makeContainer(spacing: 10)
    private let stack = UIStackView()
    private let homeButton: UIButton
    private let searchButton = UIButton(type: .system)
    private let composeButton: UIButton

    public override init(frame: CGRect) {
        self.homeButton = MossGlass.makeCircleButton(
            iconName: "house",
            iconSize: 20,
            diameter: 48,
            accessibilityLabel: "Home"
        )
        self.composeButton = MossGlass.makeCircleButton(
            iconName: "note-pencil",
            iconSize: 20,
            diameter: 48,
            accessibilityLabel: "New page"
        )
        super.init(frame: frame)
        setup()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func setup() {
        backgroundColor = .clear

        containerView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(containerView)
        NSLayoutConstraint.activate([
            containerView.topAnchor.constraint(equalTo: topAnchor),
            containerView.bottomAnchor.constraint(equalTo: bottomAnchor),
            containerView.leadingAnchor.constraint(equalTo: leadingAnchor),
            containerView.trailingAnchor.constraint(equalTo: trailingAnchor),
            heightAnchor.constraint(equalToConstant: 48)
        ])

        var searchConfig = UIButton.Configuration.glass()
        searchConfig.image = MossIcons.phosphor("magnifying-glass", size: 17)
        searchConfig.imagePadding = 9
        searchConfig.cornerStyle = .capsule
        searchConfig.baseForegroundColor = MossTheme.secondaryInk
        searchConfig.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 16)
        searchConfig.titleAlignment = .leading
        var titleAttr = AttributedString("Search workspace…")
        titleAttr.font = MossTheme.uiFont(size: 15, weight: .regular)
        searchConfig.attributedTitle = titleAttr
        searchButton.configuration = searchConfig
        searchButton.contentHorizontalAlignment = .leading
        searchButton.accessibilityIdentifier = "moss.bottom.search"
        searchButton.translatesAutoresizingMaskIntoConstraints = false
        searchButton.heightAnchor.constraint(equalToConstant: 48).isActive = true

        homeButton.accessibilityIdentifier = "moss.bottom.home"
        composeButton.accessibilityIdentifier = "moss.bottom.compose"

        homeButton.addAction(UIAction { [weak self] _ in self?.onHomeTapped?() }, for: .touchUpInside)
        searchButton.addAction(UIAction { [weak self] _ in self?.onSearchTapped?() }, for: .touchUpInside)
        composeButton.addAction(UIAction { [weak self] _ in self?.onComposeTapped?() }, for: .touchUpInside)

        stack.axis = .horizontal
        stack.alignment = .center
        stack.spacing = 10
        stack.translatesAutoresizingMaskIntoConstraints = false
        stack.addArrangedSubview(homeButton)
        stack.addArrangedSubview(searchButton)
        stack.addArrangedSubview(composeButton)
        homeButton.isHidden = true

        containerView.contentView.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: containerView.contentView.topAnchor),
            stack.bottomAnchor.constraint(equalTo: containerView.contentView.bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: containerView.contentView.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: containerView.contentView.trailingAnchor)
        ])
    }

    public func setMode(isPageMode: Bool, animated: Bool) {
        let placeholder = isPageMode ? "Search or jump…" : "Search workspace…"
        var attr = AttributedString(placeholder)
        attr.font = MossTheme.uiFont(size: 15, weight: .regular)
        var config = searchButton.configuration
        config?.attributedTitle = attr
        searchButton.configuration = config

        let update = {
            self.homeButton.isHidden = !isPageMode
            self.homeButton.alpha = isPageMode ? 1 : 0
            self.stack.layoutIfNeeded()
        }
        if animated {
            MossMotion.spring(duration: 0.30, bounce: 0.14, animations: update)
        } else {
            update()
        }
    }
}
