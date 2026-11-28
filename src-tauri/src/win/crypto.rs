use base64::{engine::general_purpose::STANDARD as B64, Engine};

#[cfg(windows)]
use windows::Win32::{
    Foundation::{LocalFree, HLOCAL},
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

/// Encrypts a sensitive string using Windows DPAPI (`CryptProtectData`) and encodes as Base64.
pub fn encrypt_secret(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }

    #[cfg(windows)]
    {
        let mut input_bytes = plaintext.as_bytes().to_vec();
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: input_bytes.len() as u32,
            pbData: input_bytes.as_mut_ptr(),
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();

        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };

        if ok.is_err() {
            return Err("DPAPI CryptProtectData failed".to_string());
        }

        let encrypted = unsafe {
            let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
            let encoded = B64.encode(slice);
            let _ = LocalFree(HLOCAL(out_blob.pbData as *mut _));
            encoded
        };

        Ok(encrypted)
    }

    #[cfg(not(windows))]
    {
        Ok(B64.encode(plaintext.as_bytes()))
    }
}

/// Decrypts a Base64-encoded DPAPI ciphertext back into plaintext.
pub fn decrypt_secret(encoded: &str) -> Result<String, String> {
    if encoded.is_empty() {
        return Ok(String::new());
    }

    let mut cipher_bytes = B64
        .decode(encoded)
        .map_err(|e| format!("Invalid base64 secret: {e}"))?;

    #[cfg(windows)]
    {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: cipher_bytes.len() as u32,
            pbData: cipher_bytes.as_mut_ptr(),
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();

        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };

        if ok.is_err() {
            return Err("DPAPI CryptUnprotectData failed".to_string());
        }

        let plaintext = unsafe {
            let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
            let text = String::from_utf8(slice.to_vec())
                .map_err(|e| format!("Decrypted secret is not valid UTF-8: {e}"))?;
            let _ = LocalFree(HLOCAL(out_blob.pbData as *mut _));
            text
        };

        Ok(plaintext)
    }

    #[cfg(not(windows))]
    {
        String::from_utf8(cipher_bytes).map_err(|e| format!("Invalid UTF-8: {e}"))
    }
}

/// Returns a masked representation suitable for UI display without leaking the secret.
pub fn mask_secret(plaintext: &str) -> String {
    let chars: Vec<char> = plaintext.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{head}••••{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_and_non_plaintext() {
        let secret = "sk-test-glimpse-1234567890abcdef";
        let encrypted = encrypt_secret(secret).expect("encrypt should succeed");
        assert_ne!(encrypted, secret);
        assert!(!encrypted.contains("glimpse"));
        let decrypted = decrypt_secret(&encrypted).expect("decrypt should succeed");
        assert_eq!(decrypted, secret);
    }

    #[test]
    fn mask_secret_hides_middle() {
        assert_eq!(mask_secret("sk-1234567890abcd"), "sk-1••••abcd");
        assert_eq!(mask_secret("short"), "••••••••");
    }
}
