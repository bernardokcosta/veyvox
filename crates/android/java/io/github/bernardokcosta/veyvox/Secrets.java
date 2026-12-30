package io.github.bernardokcosta.veyvox;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import android.util.Log;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/** Texts that only this app can read, with a key that never leaves the phone. */
final class Secrets {
    private static final String STORE = "AndroidKeyStore";
    private static final String KEY = "veyvox-secrets";
    private static final String CIPHER = "AES/GCM/NoPadding";
    private static final int TAG_BITS = 128;

    private final SharedPreferences kept;

    Secrets(Context context) {
        kept = context.getSharedPreferences("secrets", Context.MODE_PRIVATE);
    }

    synchronized String read(String name) {
        String both = kept.getString(name, null);
        if (both == null) return null;
        try {
            String[] parts = both.split(":", 2);
            Cipher cipher = Cipher.getInstance(CIPHER);
            cipher.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(TAG_BITS, bytes(parts[0])));
            return new String(cipher.doFinal(bytes(parts[1])), StandardCharsets.UTF_8);
        } catch (GeneralSecurityException | IOException | RuntimeException error) {
            // Such as after the phone lost its keys: somebody has to sign in again.
            Log.w(Shell.TAG, "a secret cannot be read", error);
            return null;
        }
    }

    synchronized void keep(String name, String secret) {
        if (secret == null) {
            kept.edit().remove(name).apply();
            return;
        }
        try {
            Cipher cipher = Cipher.getInstance(CIPHER);
            cipher.init(Cipher.ENCRYPT_MODE, key());
            byte[] hidden = cipher.doFinal(secret.getBytes(StandardCharsets.UTF_8));
            kept.edit().putString(name, text(cipher.getIV()) + ":" + text(hidden)).apply();
        } catch (GeneralSecurityException | IOException | RuntimeException error) {
            Log.e(Shell.TAG, "a secret cannot be kept", error);
        }
    }

    private static SecretKey key() throws GeneralSecurityException, IOException {
        KeyStore store = KeyStore.getInstance(STORE);
        store.load(null);
        SecretKey key = (SecretKey) store.getKey(KEY, null);
        if (key != null) return key;
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE);
        generator.init(new KeyGenParameterSpec.Builder(KEY,
            KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build());
        return generator.generateKey();
    }

    private static byte[] bytes(String text) {
        return Base64.decode(text, Base64.NO_WRAP);
    }

    private static String text(byte[] bytes) {
        return Base64.encodeToString(bytes, Base64.NO_WRAP);
    }
}
