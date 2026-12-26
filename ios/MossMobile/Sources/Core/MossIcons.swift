import UIKit

public enum MossIcons {
    private static var templateCache: [String: UIImage] = [:]

    /// Renders a bundled Phosphor Regular vector SVG at exact point size as a tintable template UIImage.
    /// Cached by `(name, size)` so scrolling cells never rasterize SVGs on the main thread.
    public static func phosphor(_ name: String, size: CGFloat = 18, tint: UIColor? = nil) -> UIImage {
        let key = "\(name)|\(Int((size * 10).rounded()))"
        let template: UIImage
        if let cached = templateCache[key] {
            template = cached
        } else {
            let assetName = "ph-\(name)"
            let base = UIImage(named: assetName) ?? UIImage(named: "ph-file") ?? UIImage()
            let rendered = renderTemplate(base, size: size)
            templateCache[key] = rendered
            template = rendered
        }
        if let tint {
            return template.withTintColor(tint, renderingMode: .alwaysOriginal)
        }
        return template
    }

    private static func renderTemplate(_ image: UIImage, size: CGFloat) -> UIImage {
        let targetSize = CGSize(width: size, height: size)
        let renderer = UIGraphicsImageRenderer(size: targetSize)
        let drawn = renderer.image { _ in
            image.draw(in: CGRect(origin: .zero, size: targetSize))
        }
        return drawn.withRenderingMode(.alwaysTemplate)
    }

    public static func iconName(for viewKind: ViewKind) -> String {
        switch viewKind {
        case .table: "table"
        case .board: "kanban"
        case .timeline: "arrows-out-line-horizontal"
        case .calendar: "calendar-blank"
        case .list: "rows"
        case .gallery: "squares-four"
        case .chart: "chart-bar"
        case .feed: "cards"
        case .map: "map-pin"
        case .dashboard: "columns"
        }
    }

    public static func iconName(for propertyKind: PropertyKind) -> String {
        switch propertyKind {
        case .title: "text-aa"
        case .text: "text-align-left"
        case .number: "hash"
        case .select: "tag"
        case .multiSelect: "list-bullets"
        case .status: "circle-half"
        case .date: "calendar-blank"
        case .person: "user"
        case .files: "images-square"
        case .checkbox: "check-square"
        case .url: "link"
        case .email: "envelope"
        case .phone: "phone"
        case .relation: "arrow-up-right"
        case .rollup: "sigma"
        case .formula: "function"
        case .createdTime, .editedTime: "clock"
        case .uniqueId: "identification-card"
        case .place: "map-pin"
        case .button: "push-pin"
        }
    }

    public static func iconName(for blockKind: BlockKind) -> String {
        switch blockKind {
        case .paragraph: "text-t"
        case .heading1: "text-h-one"
        case .heading2: "text-h-two"
        case .heading3: "text-h-three"
        case .bulletedList: "list-bullets"
        case .numberedList: "list-numbers"
        case .todo: "check-square"
        case .toggle: "caret-right"
        case .quote: "quotes"
        case .callout: "lightbulb"
        case .code: "code"
        case .divider: "minus"
        case .image: "images-square"
        case .video: "corners-out"
        case .audio: "clock"
        case .pdf: "file-text"
        case .file: "file"
        case .bookmark: "link"
        case .embed: "arrow-up-right"
        case .equation: "function"
        case .tableOfContents: "list-checks"
        case .syncedBlock: "arrow-clockwise"
        case .childPage: "file-text"
        case .simpleTable: "table"
        case .graph: "chart-bar"
        case .map: "map-pin"
        }
    }
}
