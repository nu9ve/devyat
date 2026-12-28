import Foundation

/// Splice only the top-level project value. Unknown values, numeric lexemes and
/// all unrelated manifest bytes survive without a Codable/NSNumber round trip.
enum ManifestProjectPatch {
    static func apply(_ project: SessionProject, to data: Data) throws -> Data {
        _ = try CoordinatedRetitle.json(data) // Validate JSON before scanning its byte spans.
        let bytes = Array(data)
        let whitespace: Set<UInt8> = [9, 10, 13, 32]
        func skip(_ index: Int) -> Int {
            var i = index
            while i < bytes.count && whitespace.contains(bytes[i]) { i += 1 }
            return i
        }
        func stringEnd(_ index: Int) throws -> Int {
            try CoordinatedRetitle.require(index < bytes.count && bytes[index] == 34, "invalid_manifest", "Clave JSON inválida.")
            var i = index + 1
            while i < bytes.count {
                if bytes[i] == 34 { return i + 1 }
                if bytes[i] == 92 { i += 1 }
                i += 1
            }
            throw CoordinatedRetitle.Failure(code: "invalid_manifest", detail: "String JSON truncado.")
        }
        func valueEnd(_ index: Int) throws -> Int {
            if bytes[index] == 34 { return try stringEnd(index) }
            if bytes[index] == 123 || bytes[index] == 91 {
                var depth = 1, i = index + 1
                while i < bytes.count {
                    if bytes[i] == 34 { i = try stringEnd(i); continue }
                    if bytes[i] == 123 || bytes[i] == 91 { depth += 1 }
                    if bytes[i] == 125 || bytes[i] == 93 { depth -= 1 }
                    i += 1
                    if depth == 0 { return i }
                }
            } else {
                var i = index
                while i < bytes.count && !whitespace.contains(bytes[i]) && bytes[i] != 44 && bytes[i] != 125 { i += 1 }
                return i
            }
            throw CoordinatedRetitle.Failure(code: "invalid_manifest", detail: "Valor JSON truncado.")
        }
        let brace = skip(0)
        try CoordinatedRetitle.require(brace < bytes.count && bytes[brace] == 123, "invalid_manifest", "Objeto requerido.")
        var i = skip(brace + 1), keys: Set<String> = [], projectRange: Range<Int>?
        while i < bytes.count && bytes[i] != 125 {
            let keyEnd = try stringEnd(i)
            let key = try JSONSerialization.jsonObject(with: Data(bytes[i..<keyEnd]), options: .fragmentsAllowed) as! String
            try CoordinatedRetitle.require(keys.insert(key).inserted, "invalid_manifest", "Clave duplicada: \(key).")
            let colon = skip(keyEnd)
            try CoordinatedRetitle.require(colon < bytes.count && bytes[colon] == 58, "invalid_manifest", "Falta separador JSON.")
            let start = skip(colon + 1)
            try CoordinatedRetitle.require(start < bytes.count, "invalid_manifest", "Valor ausente.")
            let end = try valueEnd(start)
            if key == "project" { projectRange = start..<end }
            i = skip(end)
            if i < bytes.count && bytes[i] == 44 { i = skip(i + 1) } else { break }
        }
        let replacement = try JSONEncoder().encode(project)
        if let range = projectRange {
            return Data(bytes[..<range.lowerBound]) + replacement + Data(bytes[range.upperBound...])
        }
        let comma = keys.isEmpty ? Data() : Data([44])
        return Data(bytes[...brace]) + Data("\"project\":".utf8) + replacement + comma + Data(bytes[(brace + 1)...])
    }
}
