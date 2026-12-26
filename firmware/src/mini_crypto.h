#pragma once
// SHA-256, AES-128-GCM and HKDF-SHA-256 through PSA Crypto, the only
// interface mbedTLS 4 (ESP-IDF 6) still exposes. Every call answers false on
// any error, and nothing decrypted or derived may be used after that.
#include <psa/crypto.h>

#include <stddef.h>
#include <stdint.h>

struct Sha256 {
    psa_hash_operation_t op = PSA_HASH_OPERATION_INIT;

    bool start() {
        stop();
        return psa_crypto_init() == PSA_SUCCESS && psa_hash_setup(&op, PSA_ALG_SHA_256) == PSA_SUCCESS;
    }
    // After a failure the operation is spent, so finish() fails as well.
    bool add(const uint8_t* data, size_t n) { return psa_hash_update(&op, data, n) == PSA_SUCCESS; }
    bool finish(uint8_t out[32]) {
        size_t n = 0;
        return psa_hash_finish(&op, out, 32, &n) == PSA_SUCCESS && n == 32;
    }
    void stop() { psa_hash_abort(&op); }
};

// One message, no associated data. Sealed text is the ciphertext and then
// its 16-byte tag; `n` is the plain length either way.
inline bool aes128_gcm(bool seal, const uint8_t key[16], const uint8_t iv[12], const uint8_t* in, size_t n,
                       uint8_t* out) {
    psa_key_attributes_t attr = PSA_KEY_ATTRIBUTES_INIT;
    psa_set_key_type(&attr, PSA_KEY_TYPE_AES);
    psa_set_key_bits(&attr, 128);
    psa_set_key_algorithm(&attr, PSA_ALG_GCM);
    psa_set_key_usage_flags(&attr, seal ? PSA_KEY_USAGE_ENCRYPT : PSA_KEY_USAGE_DECRYPT);
    psa_key_id_t id = 0;
    if (psa_crypto_init() != PSA_SUCCESS || psa_import_key(&attr, key, 16, &id) != PSA_SUCCESS) return false;
    size_t got = 0;
    const psa_status_t rc =
        seal ? psa_aead_encrypt(id, PSA_ALG_GCM, iv, 12, nullptr, 0, in, n, out, n + 16, &got)
             : psa_aead_decrypt(id, PSA_ALG_GCM, iv, 12, nullptr, 0, in, n + 16, out, n, &got);
    psa_destroy_key(id);
    return rc == PSA_SUCCESS && got == (seal ? n + 16 : n);
}

// RFC 5869 with SHA-256, for the one 16-byte key a session needs.
inline bool hkdf_sha256_16(const uint8_t* salt, size_t salt_len, const uint8_t secret[32], const uint8_t* info,
                           size_t info_len, uint8_t out[16]) {
    if (psa_crypto_init() != PSA_SUCCESS) return false;
    const psa_algorithm_t alg = PSA_ALG_HKDF(PSA_ALG_SHA_256);
    psa_key_derivation_operation_t op = PSA_KEY_DERIVATION_OPERATION_INIT;
    const bool ok =
        psa_key_derivation_setup(&op, alg) == PSA_SUCCESS &&
        psa_key_derivation_input_bytes(&op, PSA_KEY_DERIVATION_INPUT_SALT, salt, salt_len) == PSA_SUCCESS &&
        psa_key_derivation_input_bytes(&op, PSA_KEY_DERIVATION_INPUT_SECRET, secret, 32) == PSA_SUCCESS &&
        psa_key_derivation_input_bytes(&op, PSA_KEY_DERIVATION_INPUT_INFO, info, info_len) == PSA_SUCCESS &&
        psa_key_derivation_output_bytes(&op, out, 16) == PSA_SUCCESS;
    psa_key_derivation_abort(&op);
    return ok;
}
