import UIKit

/// Native iOS 26+ Liquid Glass primitives, spring animators, and tactile haptics.
public enum MossGlass {
    public static func makeGlassView(
        style: UIGlassEffect.Style = .regular,
        interactive: Bool = true,
        cornerRadius: CGFloat? = nil,
        tint: UIColor? = nil
    ) -> UIVisualEffectView {
        let effect = UIGlassEffect(style: style)
        effect.isInteractive = interactive
        effect.tintColor = tint
        let view = UIVisualEffectView(effect: effect)
        if let cornerRadius {
            view.layer.cornerRadius = cornerRadius
            view.layer.cornerCurve = .continuous
            view.clipsToBounds = true
        }
        return view
    }

    public static func makeContainer(spacing: CGFloat = 8) -> UIVisualEffectView {
        let container = UIGlassContainerEffect()
        container.spacing = spacing
        return UIVisualEffectView(effect: container)
    }

    public static func makeCircleButton(
        iconName: String,
        iconSize: CGFloat = 19,
        diameter: CGFloat = 44,
        accessibilityLabel: String
    ) -> UIButton {
        var config = UIButton.Configuration.glass()
        config.image = MossIcons.phosphor(iconName, size: iconSize)
        config.baseForegroundColor = MossTheme.ink
        config.cornerStyle = .capsule
        config.contentInsets = .zero

        let button = UIButton(configuration: config)
        button.translatesAutoresizingMaskIntoConstraints = false
        button.accessibilityLabel = accessibilityLabel
        NSLayoutConstraint.activate([
            button.widthAnchor.constraint(equalToConstant: diameter),
            button.heightAnchor.constraint(equalToConstant: diameter)
        ])
        return button
    }
}

public enum MossHaptics {
    private static let selectionGenerator = UISelectionFeedbackGenerator()
    private static let lightImpact = UIImpactFeedbackGenerator(style: .light)
    private static let mediumImpact = UIImpactFeedbackGenerator(style: .medium)
    private static let notificationGenerator = UINotificationFeedbackGenerator()

    public static func tick() {
        selectionGenerator.selectionChanged()
    }

    public static func tap() {
        lightImpact.impactOccurred(intensity: 0.65)
    }

    public static func lift() {
        mediumImpact.impactOccurred(intensity: 0.8)
    }

    public static func success() {
        notificationGenerator.notificationOccurred(.success)
    }
}

public enum MossMotion {
    public static func spring(
        duration: TimeInterval = 0.34,
        bounce: CGFloat = 0.16,
        animations: @escaping () -> Void,
        completion: ((Bool) -> Void)? = nil
    ) {
        if UIAccessibility.isReduceMotionEnabled {
            animations()
            completion?(true)
            return
        }
        UIView.animate(
            springDuration: duration,
            bounce: bounce,
            initialSpringVelocity: 0,
            options: [.allowUserInteraction, .beginFromCurrentState],
            animations: animations,
            completion: completion
        )
    }
}
