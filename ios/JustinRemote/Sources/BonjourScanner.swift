import Foundation

final class BonjourScanner: NSObject, NetServiceBrowserDelegate, NetServiceDelegate {
    private var browser: NetServiceBrowser?
    private var resolving: [NetService] = []
    private let onFound: (String, String, String, UInt16) -> Void

    init(onFound: @escaping (String, String, String, UInt16) -> Void) {
        self.onFound = onFound
        super.init()
    }

    func start() {
        stop()
        let b = NetServiceBrowser()
        b.delegate = self
        b.searchForServices(ofType: "_androidtvremote2._tcp.", inDomain: "local.")
        browser = b
    }

    func stop() {
        browser?.stop()
        browser = nil
        resolving.forEach { $0.stop() }
        resolving.removeAll()
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        service.delegate = self
        resolving.append(service)
        service.resolve(withTimeout: 5.0)
    }

    func netServiceDidResolveAddress(_ sender: NetService) {
        guard let addrs = sender.addresses else { return }
        for data in addrs {
            if let ip = ipv4String(from: data) {
                let name = sender.name.isEmpty ? ip : sender.name
                let slug = name.lowercased()
                    .map { $0.isLetter || $0.isNumber ? $0 : "-" }
                let id = String(slug).trimmingCharacters(in: CharacterSet(charactersIn: "-"))
                let port = sender.port > 0 ? UInt16(sender.port) : 6466
                onFound(id.isEmpty ? "tv-\(ip)" : id, name, ip, port)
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
