import Foundation

final class BonjourScanner: NSObject, NetServiceBrowserDelegate, NetServiceDelegate {
    private var browsers: [(NetServiceBrowser, String)] = []
    private var resolving: [(NetService, String)] = []
    private let onFound: (String, String, String, UInt16, String) -> Void

    init(onFound: @escaping (String, String, String, UInt16, String) -> Void) {
        self.onFound = onFound
        super.init()
    }

    func start() {
        stop()
        let targets = [
            ("_androidtvremote2._tcp.", "android_tv"),
            ("_samsungmsf._tcp.", "samsung_tizen"),
            ("_webos._tcp.", "lg_webos"),
        ]
        for (serviceType, proto) in targets {
            let b = NetServiceBrowser()
            b.delegate = self
            b.searchForServices(ofType: serviceType, inDomain: "local.")
            browsers.append((b, proto))
        }
    }

    func stop() {
        browsers.forEach { $0.0.stop() }
        browsers.removeAll()
        resolving.forEach { $0.0.stop() }
        resolving.removeAll()
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        let proto = browsers.first(where: { $0.0 === browser })?.1 ?? "android_tv"
        service.delegate = self
        resolving.append((service, proto))
        service.resolve(withTimeout: 5.0)
    }

    func netServiceDidResolveAddress(_ sender: NetService) {
        let proto = resolving.first(where: { $0.0 === sender })?.1 ?? "android_tv"
        guard let addrs = sender.addresses else { return }
        for data in addrs {
            if let ip = ipv4String(from: data) {
                let name = sender.name.isEmpty ? ip : sender.name
                let rawSlug = name.unicodeScalars.map { s -> Character in
                    let v = s.value
                    let isAsciiAlnum = (v >= 48 && v <= 57) || (v >= 65 && v <= 90) || (v >= 97 && v <= 122)
                    return isAsciiAlnum ? Character(UnicodeScalar(v)!).lowercased().first! : "-"
                }
                let collapsed = String(rawSlug)
                    .split(separator: "-", omittingEmptySubsequences: true)
                    .joined(separator: "-")
                let id = collapsed.isEmpty ? "tv-\(ip.replacingOccurrences(of: ".", with: "-"))" : collapsed
                let fallbackPort: UInt16 = proto == "samsung_tizen" ? 8002 : (proto == "lg_webos" ? 3001 : 6466)
                let port = sender.port > 0 ? UInt16(sender.port) : fallbackPort
                onFound(id, name, ip, port, proto)
                break
            }
        }
    }

    private func ipv4String(from data: Data) -> String? {
        data.withUnsafeBytes { raw -> String? in
            guard let ptr = raw.baseAddress?.assumingMemoryBound(to: sockaddr.self),
                  ptr.pointee.sa_family == sa_family_t(AF_INET) else {
                return nil
            }
            var addr = raw.baseAddress!.assumingMemoryBound(to: sockaddr_in.self).pointee.sin_addr
            var buf = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
            guard inet_ntop(AF_INET, &addr, &buf, socklen_t(INET_ADDRSTRLEN)) != nil else {
                return nil
            }
            let ip = String(cString: buf)
            if ip.hasPrefix("127.") || ip.hasPrefix("169.254.") { return nil }
            return ip
        }
    }
}
