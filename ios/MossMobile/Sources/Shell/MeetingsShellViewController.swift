import UIKit

/// Clean Meetings tab shell matching the recording's centered empty layout (audio deferred).
public final class MeetingsShellViewController: UIViewController {
    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = MossTheme.canvas

        let stack = UIStackView()
        stack.axis = .vertical
        stack.alignment = .center
        stack.spacing = 10
        stack.translatesAutoresizingMaskIntoConstraints = false

        let icon = UIImageView(image: MossIcons.phosphor("clock", size: 32))
        icon.tintColor = MossTheme.secondaryInk

        let title = UILabel()
        title.text = "No meetings yet"
        title.font = MossTheme.uiFont(size: 18, weight: .semibold)
        title.textColor = MossTheme.ink

        let subtitle = UILabel()
        subtitle.text = "Local meeting recordings and on-device transcripts will live here."
        subtitle.font = MossTheme.uiFont(size: 14.5)
        subtitle.textColor = MossTheme.secondaryInk
        subtitle.textAlignment = .center
        subtitle.numberOfLines = 0

        stack.addArrangedSubview(icon)
        stack.addArrangedSubview(title)
        stack.addArrangedSubview(subtitle)

        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            stack.centerYAnchor.constraint(equalTo: view.centerYAnchor, constant: -24),
            stack.leadingAnchor.constraint(greaterThanOrEqualTo: view.leadingAnchor, constant: 44),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: view.trailingAnchor, constant: -44)
        ])
    }
}
