import CryptoKit
import Foundation

// Sparkle exports its Ed25519 seed as base64. Print only the public key.
let encoded = try String(contentsOfFile: CommandLine.arguments[1], encoding: .utf8)
guard let seed = Data(base64Encoded: encoded.trimmingCharacters(in: .whitespacesAndNewlines)),
      let key = try? Curve25519.Signing.PrivateKey(rawRepresentation: seed) else {
    exit(1)
}
print(key.publicKey.rawRepresentation.base64EncodedString())
