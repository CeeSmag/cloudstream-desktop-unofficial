@file:JvmName("OrdinarySecurity")

package com.example.byname.ordinary

import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.MessageDigestSpi
import java.security.Provider
import java.security.SecureRandom
import java.security.Security
import java.security.Signature
import java.security.spec.PKCS8EncodedKeySpec
import java.security.spec.X509EncodedKeySpec
import java.util.logging.Level
import java.util.logging.Logger
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.IvParameterSpec
import javax.crypto.spec.PBEKeySpec
import javax.crypto.spec.SecretKeySpec

/** A made-up plugin that uses the JDK's security as plugins do: digests, keys and ciphers, now and then a provider of its own. */
private fun ByteArray.hex() = joinToString("") { "%02x".format(it) }

fun digests(): Boolean = MessageDigest.getInstance("MD5").digest("a".toByteArray()).hex() == "0cc175b9c0f1b6a831c399e269772661" &&
    MessageDigest.getInstance("SHA-256").digest(ByteArray(0)).hex().startsWith("e3b0c442")

fun cipher(): Boolean {
    val key = SecretKeySpec(ByteArray(16) { 1 }, "AES")
    fun run(mode: Int, data: ByteArray) = Cipher.getInstance("AES/CBC/PKCS5Padding").apply { init(mode, key, IvParameterSpec(ByteArray(16))) }.doFinal(data)
    return String(run(Cipher.DECRYPT_MODE, run(Cipher.ENCRYPT_MODE, "hello".toByteArray()))) == "hello"
}

fun keysAndMacs(): Boolean = SecretKeyFactory.getInstance("PBKDF2WithHmacSHA1").generateSecret(PBEKeySpec("p".toCharArray(), byteArrayOf(1), 2, 128)).encoded.size == 16 &&
    Mac.getInstance("HmacSHA256").apply { init(SecretKeySpec(byteArrayOf(1), "HmacSHA256")) }.doFinal(byteArrayOf(2)).size == 32

fun signature(): Boolean {
    val pair = KeyPairGenerator.getInstance("RSA").apply { initialize(1024, SecureRandom()) }.generateKeyPair()
    val factory = KeyFactory.getInstance("RSA")
    val signed = Signature.getInstance("SHA256withRSA").apply { initSign(factory.generatePrivate(PKCS8EncodedKeySpec(pair.private.encoded))); update(1) }.sign()
    return Signature.getInstance("SHA256withRSA").apply { initVerify(factory.generatePublic(X509EncodedKeySpec(pair.public.encoded))); update(1) }.verify(signed)
}

fun emptyKeyStore(): Boolean = KeyStore.getInstance(KeyStore.getDefaultType()).apply { load(null, null) }.size() == 0

class Own : MessageDigestSpi() {
    private var sum = 0
    override fun engineUpdate(input: Byte) { sum += input }
    override fun engineUpdate(input: ByteArray, offset: Int, length: Int) { for (at in offset until offset + length) sum += input[at] }
    override fun engineDigest(): ByteArray = byteArrayOf(sum.toByte())
    override fun engineReset() { sum = 0 }
}

@Suppress("DEPRECATION")
private class OwnProvider : Provider("MadeUp", 1.0, "made up") {
    init { put("MessageDigest.SUM", Own::class.java.name) }
}

fun ownProvider(): Boolean = MessageDigest.getInstance("SUM", OwnProvider()).digest(byteArrayOf(1, 2, 3)).single().toInt() == 6

fun logging(): Boolean = Logger.getLogger("made.up").apply { level = Level.WARNING }.isLoggable(Level.SEVERE)

/** A setting of the whole program is left out, and nothing goes wrong. */
fun systemSetting(): Boolean = System.setProperty("made.up.setting", "1") == null && System.clearProperty("made.up.setting") == null

/** What many copy to get long keys; the JDK has them anyway. */
fun securitySetting(): Boolean {
    Security.setProperty("crypto.policy", "unlimited")
    return Cipher.getMaxAllowedKeyLength("AES") > 256 && SecureRandom.getInstance("SHA1PRNG").generateSeed(4).size == 4
}

fun systemUse(): Boolean = System.currentTimeMillis() > 0 && System.nanoTime() != 0L && System.lineSeparator() == "\n" || System.lineSeparator() == "\r\n"
