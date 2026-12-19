import Foundation

struct RemoteUpdateInfo: Identifiable, Equatable {
    let id: String
    let version: String
    let notes: String
    let downloadURL: URL
    let releasePageURL: URL
    let sizeBytes: Int64
}

enum AppUpdateChecker {
    static let repo = "natt1502/justin-remote"
    static let altSourceURL = "https://raw.githubusercontent.com/natt1502/justin-remote/main/source.json"

    private static let lastCheckKey = "jr_last_update_check_ms"
    private static let skippedVersionKey = "jr_skipped_update_ver"
    private static let throttleMs: Int64 = 3 * 60 * 60 * 1_000

    static var currentVersion: String {
        (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "1.0.0"
    }

    static func isNewer(_ remote: String, than current: String) -> Bool {
        let rParts = parseVersionParts(remote)
        let cParts = parseVersionParts(current)
        let count = max(rParts.count, cParts.count)
        for i in 0..<count {
            let rv = i < rParts.count ? rParts[i] : 0
            let cv = i < cParts.count ? cParts[i] : 0
            if rv != cv { return rv > cv }
        }
        return false
    }

    private static func parseVersionParts(_ raw: String) -> [Int] {
        var cleaned = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if cleaned.hasPrefix("v") || cleaned.hasPrefix("V") {
            cleaned.removeFirst()
        }
        if let cut = cleaned.firstIndex(where: { $0 == "-" || $0 == "+" }) {
            cleaned = String(cleaned[..<cut])
        }
        return cleaned.split(separator: ".").map { Int($0) ?? 0 }
    }

    static func markSkipped(_ version: String) {
        UserDefaults.standard.set(version, forKey: skippedVersionKey)
    }

    static func formattedSize(_ bytes: Int64) -> String {
        guard bytes > 0 else { return "" }
        if bytes >= 1_048_576 {
            return String(format: "%.1f MB", Double(bytes) / 1_048_576.0)
        }
        return String(format: "%.0f KB", max(1.0, Double(bytes) / 1024.0))
    }

    static func checkLatest(force: Bool = false) async -> RemoteUpdateInfo? {
        let defaults = UserDefaults.standard
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000.0)
        if !force {
            let last = Int64(defaults.double(forKey: lastCheckKey))
            if last > 0 && (nowMs - last) < throttleMs {
                return nil
            }
        }
        defaults.set(Double(nowMs), forKey: lastCheckKey)

        guard let apiURL = URL(string: "https://api.github.com/repos/\(repo)/releases/latest") else {
            return nil
        }
        var req = URLRequest(url: apiURL)
        req.timeoutInterval = 8
        req.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        req.setValue("JustinRemote-iOS/\(currentVersion)", forHTTPHeaderField: "User-Agent")

        guard let (data, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse,
              (200...299).contains(http.statusCode),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let tag = obj["tag_name"] as? String else {
            return nil
        }

        let ver = tag.trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: #"^[vV]"#, with: "", options: .regularExpression)
        guard !ver.isEmpty, isNewer(ver, than: currentVersion) else {
            return nil
        }
        if !force && defaults.string(forKey: skippedVersionKey) == ver {
            return nil
        }

        let htmlStr = (obj["html_url"] as? String) ?? "https://github.com/\(repo)/releases/latest"
        guard let releasePageURL = URL(string: htmlStr) else { return nil }

        var downloadURL = releasePageURL
        var sizeBytes: Int64 = 0
        if let assets = obj["assets"] as? [[String: Any]] {
            if let ipa = assets.first(where: { (($0["name"] as? String) ?? "").lowercased().hasSuffix(".ipa") }) {
                if let dl = ipa["browser_download_url"] as? String, let parsed = URL(string: dl) {
                    downloadURL = parsed
                }
                if let sz = ipa["size"] as? NSNumber {
                    sizeBytes = sz.int64Value
                }
            }
        }

        let rawNotes = ((obj["body"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        return RemoteUpdateInfo(
            id: ver,
            version: ver,
            notes: rawNotes,
            downloadURL: downloadURL,
            releasePageURL: releasePageURL,
            sizeBytes: sizeBytes
        )
    }
}
