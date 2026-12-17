// Create a code-signing identity in the user's login keychain once.
// Only the public RSA key is encoded. The private key never leaves Security.
import CryptoKit
import Foundation
import Security

let title = "Mini Display Local Signing"

func fail(_ why: String) -> Never {
    FileHandle.standardError.write(Data((why + "\n").utf8))
    exit(1)
}

func check(_ code: OSStatus, _ action: String) {
    if code != errSecSuccess {
        fail("\(action) (\(code)): \(SecCopyErrorMessageString(code, nil) as String? ?? "Keychain error")")
    }
}

// X.509 uses DER. This encoder only needs short lengths and up to two
// length octets for a 3072-bit key and a single short name.
func der(_ tag: UInt8, _ bytes: Data) -> Data {
    let n = bytes.count
    precondition(n < 65536)
    let len: [UInt8]
    if n < 128 { len = [UInt8(n)] }
    else if n < 256 { len = [0x81, UInt8(n)] }
    else { len = [0x82, UInt8(n >> 8), UInt8(n & 255)] }
    return Data([tag] + len) + bytes
}
func seq(_ fields: Data...) -> Data { der(0x30, fields.reduce(Data(), +)) }
func oid(_ bytes: UInt8...) -> Data { der(6, Data(bytes)) }
func bits(_ bytes: Data) -> Data { der(3, Data([0]) + bytes) }

func makeCertificate(_ signer: SecKey, name: String) -> SecCertificate {
    guard let publicKey = SecKeyCopyPublicKey(signer),
          let rsa = SecKeyCopyExternalRepresentation(publicKey, nil) as Data? else {
        fail("Could not encode the public key.")
    }
    let commonName = seq(der(0x31, seq(oid(0x55, 4, 3), der(12, Data(name.utf8)))))
    let rsaEncryption = seq(oid(42,134,72,134,247,13,1,1,1), Data([5,0]))
    let sha256RSA = seq(oid(42,134,72,134,247,13,1,1,11), Data([5,0]))
    let time = DateFormatter()
    time.locale = Locale(identifier: "en_US_POSIX")
    time.timeZone = TimeZone(secondsFromGMT: 0)
    time.dateFormat = "yyMMddHHmmss'Z'"
    let now = Date()
    let validity = seq(der(23, Data(time.string(from: now.addingTimeInterval(-300)).utf8)),
                       der(23, Data(time.string(from: now.addingTimeInterval(15 * 365 * 86400)).utf8)))
    let critical = Data([1,1,255])
    let leaf = seq(oid(85,29,19), critical, der(4, seq()))
    let digitalSignature = seq(oid(85,29,15), critical, der(4, Data([3,2,7,128])))
    let codeSigning = seq(oid(85,29,37), critical, der(4, seq(oid(43,6,1,5,5,7,3,3))))
    let extensions = der(0xa3, seq(leaf, digitalSignature, codeSigning))
    var serial = Data(count: 16)
    check(serial.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, $0.count, $0.baseAddress!) }, "Serial")
    serial[0] = (serial[0] & 0x7f) | 1
    let tbs = seq(Data([0xa0,3,2,1,2]), der(2, serial), sha256RSA, commonName, validity,
                  commonName, seq(rsaEncryption, bits(rsa)), extensions)
    let algorithm = SecKeyAlgorithm.rsaSignatureMessagePKCS1v15SHA256
    var error: Unmanaged<CFError>?
    guard let signature = SecKeyCreateSignature(signer, algorithm, tbs as CFData, &error),
          SecKeyVerifySignature(publicKey, algorithm, tbs as CFData, signature, nil),
          let cert = SecCertificateCreateWithData(nil, seq(tbs, sha256RSA, bits(signature as Data)) as CFData) else {
        fail("Certificate signature failed. \(String(describing: error?.takeRetainedValue()))")
    }
    return cert
}

func makeKey(_ attributes: [CFString: Any]) -> SecKey {
    var options = attributes
    options[kSecAttrKeyType] = kSecAttrKeyTypeRSA
    options[kSecAttrKeySizeInBits] = 3072
    var error: Unmanaged<CFError>?
    guard let key = SecKeyCreateRandomKey(options as CFDictionary, &error) else {
        fail("Could not create key. \(String(describing: error?.takeRetainedValue()))")
    }
    return key
}

if CommandLine.arguments.dropFirst() == ["--test-encoding"] {
    // Ephemeral test key. No keychain search, add or change.
    let test = makeCertificate(makeKey([:]), name: "Encoding test")
    FileHandle.standardOutput.write(SecCertificateCopyData(test) as Data)
    exit(0)
}

guard CommandLine.arguments.dropFirst() == ["--create"] else {
    fail("Run with --create only on the development Mac.")
}
let path = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Keychains/login.keychain-db")
var opened: SecKeychain?
check(SecKeychainOpen(path.path, &opened), "Open login keychain")
guard let login = opened else { fail("No login keychain") }
var defaultChain: SecKeychain?
check(SecKeychainCopyDefault(&defaultChain), "Read default keychain")
guard let current = defaultChain, CFEqual(login, current) else {
    fail("The login keychain must be the default. No key was created.")
}

func existing(_ kind: CFString) -> CFTypeRef? {
    let query: [CFString: Any] = [kSecClass: kind, kSecMatchSearchList: [login],
                                  kSecAttrLabel: title, kSecReturnRef: true]
    var result: CFTypeRef?
    let rc = SecItemCopyMatching(query as CFDictionary, &result)
    if rc == errSecItemNotFound { return nil }
    check(rc, "Check existing signing identity")
    return result
}

func fingerprint(_ certificate: SecCertificate) -> String {
    // codesign uses the certificate's SHA-1 fingerprint as its selector.
    Insecure.SHA1.hash(data: SecCertificateCopyData(certificate) as Data).map { String(format: "%02X", $0) }.joined()
}

if let found = existing(kSecClassCertificate) {
    print(fingerprint(found as! SecCertificate))
    exit(0)
}
guard existing(kSecClassKey) == nil else {
    fail("There is already a key with this name. Check it in Keychain Access before creating any certificate.")
}
var codesign: SecTrustedApplication?
var creator: SecTrustedApplication?
check(SecTrustedApplicationCreateFromPath("/usr/bin/codesign", &codesign), "Identify codesign")
check(SecTrustedApplicationCreateFromPath(nil, &creator), "Identify the creator")
var access: SecAccess?
check(SecAccessCreate(title as CFString, [creator!, codesign!] as CFArray, &access), "Create access list")
let keyAttributes: [CFString: Any] = [
    kSecAttrIsPermanent: true, kSecAttrIsExtractable: false, kSecAttrIsSensitive: true,
    kSecAttrLabel: title, kSecAttrAccess: access!, kSecAttrApplicationTag: Data("com.minidisplay.signing".utf8)
]
let privateKey = makeKey([kSecUseKeychain: login, kSecPrivateKeyAttrs: keyAttributes])
let certificate = makeCertificate(privateKey, name: title)
let add: [CFString: Any] = [
    kSecClass: kSecClassCertificate, kSecUseKeychain: login, kSecValueRef: certificate, kSecAttrLabel: title
]
check(SecItemAdd(add as CFDictionary, nil), "Save signing certificate")
var identity: SecIdentity?
check(SecIdentityCreateWithCertificate(login, certificate, &identity), "Find identity in login keychain")
print(fingerprint(certificate))
