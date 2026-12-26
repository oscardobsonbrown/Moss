import CoreText
import UIKit

public enum MossTheme {
    // MARK: - Dynamic Semantic Surfaces (Light & Dark)

    public static let canvas = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x191919) : UIColor(hex: 0xFFFFFF)
    }

    public static let surface = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x202020) : UIColor(hex: 0xF7F7F5)
    }

    public static let card = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x262626) : UIColor(hex: 0xFFFFFF)
    }

    public static let elevated = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x2C2C2E) : UIColor(hex: 0xF2F2F0)
    }

    public static let groupedSheetBg = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x1C1C1E) : UIColor(hex: 0xF2F2F7)
    }

    public static let groupedRowBg = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x252527) : UIColor(hex: 0xFFFFFF)
    }

    public static let ink = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0xECECEC) : UIColor(hex: 0x191919)
    }

    public static let secondaryInk = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x9B9A97) : UIColor(hex: 0x6B6B6B)
    }

    public static let mutedInk = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x6B6B6E) : UIColor(hex: 0x9B9A97)
    }

    public static let hairline = UIColor { tc in
        tc.userInterfaceStyle == .dark
            ? UIColor(white: 1.0, alpha: 0.085)
            : UIColor(white: 0.0, alpha: 0.085)
    }

    public static let accent = UIColor(hex: 0x2383E2)
    public static let destructive = UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0xEB5757) : UIColor(hex: 0xE03E3E)
    }

    public static let commentHighlight = UIColor(hex: 0xF5C542).withAlphaComponent(0.24)
    public static let commentUnderline = UIColor(hex: 0xD99B00)

    // MARK: - Option Pill Colors (Notion / Moss Palette)

    public static func optionBackground(_ name: String) -> UIColor {
        UIColor { tc in
            let dark = tc.userInterfaceStyle == .dark
            switch name.lowercased() {
            case "blue": return dark ? UIColor(hex: 0x1D3349) : UIColor(hex: 0xD3E5EF)
            case "green": return dark ? UIColor(hex: 0x1E372A) : UIColor(hex: 0xDBEDDB)
            case "orange": return dark ? UIColor(hex: 0x452C1A) : UIColor(hex: 0xFADEC9)
            case "purple": return dark ? UIColor(hex: 0x352546) : UIColor(hex: 0xE8DEEE)
            case "pink": return dark ? UIColor(hex: 0x432333) : UIColor(hex: 0xF5E0E9)
            case "red": return dark ? UIColor(hex: 0x492524) : UIColor(hex: 0xFFE2DD)
            case "yellow": return dark ? UIColor(hex: 0x44391A) : UIColor(hex: 0xFDECC8)
            case "brown": return dark ? UIColor(hex: 0x3B2C24) : UIColor(hex: 0xEEE0DA)
            default: return dark ? UIColor(hex: 0x323234) : UIColor(hex: 0xE8E8E6)
            }
        }
    }

    public static func optionInk(_ name: String) -> UIColor {
        UIColor { tc in
            let dark = tc.userInterfaceStyle == .dark
            switch name.lowercased() {
            case "blue": return dark ? UIColor(hex: 0x6BB5FF) : UIColor(hex: 0x183347)
            case "green": return dark ? UIColor(hex: 0x6CD49B) : UIColor(hex: 0x1C3829)
            case "orange": return dark ? UIColor(hex: 0xF5A866) : UIColor(hex: 0x49290E)
            case "purple": return dark ? UIColor(hex: 0xB892F8) : UIColor(hex: 0x412454)
            case "pink": return dark ? UIColor(hex: 0xEE8CB9) : UIColor(hex: 0x4C2337)
            case "red": return dark ? UIColor(hex: 0xF4847C) : UIColor(hex: 0x5D1715)
            case "yellow": return dark ? UIColor(hex: 0xEBD06D) : UIColor(hex: 0x402C1B)
            case "brown": return dark ? UIColor(hex: 0xD0A38A) : UIColor(hex: 0x442A1E)
            default: return dark ? UIColor(hex: 0xD4D4D8) : UIColor(hex: 0x32302C)
            }
        }
    }

    public static func optionDot(_ name: String) -> UIColor {
        switch name.lowercased() {
        case "blue": UIColor(hex: 0x3B82F6)
        case "green": UIColor(hex: 0x22C55E)
        case "orange": UIColor(hex: 0xF97316)
        case "purple": UIColor(hex: 0xA855F7)
        case "pink": UIColor(hex: 0xEC4899)
        case "red": UIColor(hex: 0xEF4444)
        case "yellow": UIColor(hex: 0xEAB308)
        case "brown": UIColor(hex: 0xA16207)
        default: UIColor(hex: 0x71717A)
        }
    }

    // MARK: - Bundled Moss Typography (Geist Sans, Geist Serif / Sentient, Geist Mono)

    private static var sansFamilyName: String = "Geist"
    private static var serifFamilyName: String = "Geist Serif"
    private static var monoFamilyName: String = "Geist Mono"
    private static var fontsRegistered = false

    public static func registerBundledFonts() {
        guard !fontsRegistered else { return }
        fontsRegistered = true
        let files = ["Geist", "Geist-Italic", "GeistSerif", "GeistMono", "GeistMono-Italic"]
        for name in files {
            if let url = Bundle.main.url(forResource: name, withExtension: "ttf", subdirectory: "Fonts")
                ?? Bundle.main.url(forResource: name, withExtension: "ttf")
            {
                CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
            }
        }
        // Discover exact family names registered by CoreText
        for family in UIFont.familyNames {
            let lower = family.lowercased()
            if lower.contains("geist") && lower.contains("mono") {
                monoFamilyName = family
            } else if lower.contains("geist") && lower.contains("serif") {
                serifFamilyName = family
            } else if lower == "geist" || (lower.contains("geist") && !lower.contains("mono") && !lower.contains("serif")) {
                sansFamilyName = family
            }
        }
    }

    public static func uiFont(size: CGFloat, weight: UIFont.Weight = .regular) -> UIFont {
        registerBundledFonts()
        return makeFont(family: sansFamilyName, size: size, weight: weight)
    }

    public static func monoFont(size: CGFloat, weight: UIFont.Weight = .regular) -> UIFont {
        registerBundledFonts()
        return makeFont(family: monoFamilyName, size: size, weight: weight)
    }

    public static func pageFont(
        _ style: PageFont,
        size: CGFloat,
        weight: UIFont.Weight = .regular,
        smallText: Bool = false
    ) -> UIFont {
        registerBundledFonts()
        let scaled = smallText ? max(11, size - 2.0) : size
        let family: String = switch style {
        case .default: sansFamilyName
        case .serif: serifFamilyName
        case .mono: monoFamilyName
        }
        return makeFont(family: family, size: scaled, weight: weight)
    }

    private static func makeFont(family: String, size: CGFloat, weight: UIFont.Weight) -> UIFont {
        let baseDescriptor = UIFontDescriptor(fontAttributes: [
            .family: family,
            .traits: [UIFontDescriptor.TraitKey.weight: weight]
        ])
        let font = UIFont(descriptor: baseDescriptor, size: size)
        if font.familyName.lowercased().contains("geist") {
            return font
        }
        return UIFont.systemFont(ofSize: size, weight: weight)
    }

    public static func applyThemePreference(_ pref: String, to window: UIWindow?) {
        guard let window else { return }
        switch pref {
        case "light": window.overrideUserInterfaceStyle = .light
        case "dark": window.overrideUserInterfaceStyle = .dark
        default: window.overrideUserInterfaceStyle = .unspecified
        }
    }
}

public extension UIColor {
    convenience init(hex: UInt32, alpha: CGFloat = 1.0) {
        let r = CGFloat((hex >> 16) & 0xFF) / 255.0
        let g = CGFloat((hex >> 8) & 0xFF) / 255.0
        let b = CGFloat(hex & 0xFF) / 255.0
        self.init(red: r, green: g, blue: b, alpha: alpha)
    }

    convenience init?(hexString: String) {
        let cleaned = hexString.trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "#", with: "")
        guard cleaned.count == 6, let val = UInt32(cleaned, radix: 16) else { return nil }
        self.init(hex: val)
    }
}
