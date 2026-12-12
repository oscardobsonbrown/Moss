import UIKit

/// Scroll-driven iOS 26/27 progressive optical-defocus page header powered directly by
/// Apple's public `UIScrollEdgeEffect.Style.soft` + `UIScrollEdgeElementContainerInteraction`.
public final class MossPageTopBar: UIView {
    public var onBack: (() -> Void)?
    public var onMore: (() -> Void)?

    private let veilLayer = CAGradientLayer()
    private let backButton: UIButton
    private let titleStack = UIStackView()
    private let titleRow = UIStackView()
    private let iconLabel = UILabel()
    private let titleLabel = UILabel()
    private let subtitleLabel = UILabel()
    private let moreButton: UIButton
    private var edgeInteraction: UIScrollEdgeElementContainerInteraction?

    public override init(frame: CGRect) {
        self.backButton = MossGlass.makeCircleButton(
            iconName: "caret-left",
            iconSize: 18,
            diameter: 38,
            accessibilityLabel: "Back"
        )
        self.moreButton = MossGlass.makeCircleButton(
            iconName: "dots-three",
            iconSize: 20,
            diameter: 38,
            accessibilityLabel: "Page actions"
        )
        super.init(frame: frame)
        setup()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func setup() {
        backgroundColor = .clear
        clipsToBounds = false

        veilLayer.startPoint = CGPoint(x: 0.5, y: 0.0)
        veilLayer.endPoint = CGPoint(x: 0.5, y: 1.0)
        veilLayer.locations = [0.0, 0.55, 0.82, 1.0]
        veilLayer.opacity = 0
        layer.addSublayer(veilLayer)

        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: MossPageTopBar, _) in
            self.updateVeilColors()
        }
        updateVeilColors()

        backButton.addAction(UIAction { [weak self] _ in self?.onBack?() }, for: .touchUpInside)

        iconLabel.font = MossTheme.uiFont(size: 15)
        iconLabel.setContentHuggingPriority(.required, for: .horizontal)
        iconLabel.setContentCompressionResistancePriority(.required, for: .horizontal)
        iconLabel.isHidden = true

        titleLabel.font = MossTheme.uiFont(size: 16, weight: .semibold)
        titleLabel.textColor = MossTheme.ink
        titleLabel.textAlignment = .center
        titleLabel.lineBreakMode = .byTruncatingTail

        titleRow.axis = .horizontal
        titleRow.spacing = 5
        titleRow.alignment = .center
        titleRow.addArrangedSubview(iconLabel)
        titleRow.addArrangedSubview(titleLabel)

        subtitleLabel.font = MossTheme.uiFont(size: 11.5, weight: .regular)
        subtitleLabel.textColor = MossTheme.secondaryInk
        subtitleLabel.textAlignment = .center
        subtitleLabel.lineBreakMode = .byTruncatingTail

        titleStack.axis = .vertical
        titleStack.spacing = 0
        titleStack.alignment = .center
        titleStack.alpha = 0
        titleStack.translatesAutoresizingMaskIntoConstraints = false
        titleStack.addArrangedSubview(titleRow)
        titleStack.addArrangedSubview(subtitleLabel)

        moreButton.accessibilityIdentifier = "moss.page.more"
        moreButton.addAction(UIAction { [weak self] _ in self?.onMore?() }, for: .touchUpInside)

        addSubview(backButton)
        addSubview(titleStack)
        addSubview(moreButton)

        NSLayoutConstraint.activate([
            backButton.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 14),
            backButton.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -18),

            moreButton.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -14),
            moreButton.centerYAnchor.constraint(equalTo: backButton.centerYAnchor),

            titleStack.centerXAnchor.constraint(equalTo: centerXAnchor),
            titleStack.centerYAnchor.constraint(equalTo: backButton.centerYAnchor),
            titleStack.leadingAnchor.constraint(greaterThanOrEqualTo: backButton.trailingAnchor, constant: 12),
            titleStack.trailingAnchor.constraint(lessThanOrEqualTo: moreButton.leadingAnchor, constant: -12)
        ])
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        veilLayer.frame = CGRect(x: 0, y: 0, width: bounds.width, height: bounds.height + 16)
    }

    private func updateVeilColors() {
        let base = MossTheme.canvas.resolvedColor(with: traitCollection)
        veilLayer.colors = [
            base.withAlphaComponent(0.72).cgColor,
            base.withAlphaComponent(0.56).cgColor,
            base.withAlphaComponent(0.22).cgColor,
            base.withAlphaComponent(0.0).cgColor
        ]
    }

    public func attach(to scrollView: UIScrollView) {
        if let existing = edgeInteraction {
            removeInteraction(existing)
        }
        scrollView.topEdgeEffect.isHidden = false
        scrollView.topEdgeEffect.style = .soft
        let interaction = UIScrollEdgeElementContainerInteraction()
        interaction.scrollView = scrollView
        interaction.edge = .top
        addInteraction(interaction)
        edgeInteraction = interaction
    }

    public func configure(title: String, subtitle: String?, icon: String? = nil) {
        let trimmedIcon = icon?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        iconLabel.text = trimmedIcon
        iconLabel.isHidden = trimmedIcon.isEmpty
        titleLabel.text = title
        subtitleLabel.text = subtitle
        subtitleLabel.isHidden = (subtitle == nil || subtitle?.isEmpty == true)
    }

    public func setScrollProgress(_ progress: CGFloat) {
        let clamped = max(0, min(1, progress))
        titleStack.alpha = clamped
        veilLayer.opacity = Float(clamped)
    }
}
