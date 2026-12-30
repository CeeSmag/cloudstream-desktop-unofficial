@file:Suppress("UNCHECKED_CAST")

package com.example.reflection.sealed

import java.security.AlgorithmParameters
import java.security.Key
import java.security.Provider
import java.security.SecureRandom
import java.security.spec.AlgorithmParameterSpec
import javax.crypto.Cipher
import javax.crypto.CipherSpi
import javax.crypto.SealedObject
import javax.crypto.spec.SecretKeySpec

// A made-up plugin with a cipher of its own, which "decrypts" to whatever bytes the test puts here.
// `SealedObject` reads an object from them, a Kotlin reference to a forbidden member for instance.

object Bytes {
    @JvmField
    var content: ByteArray = ByteArray(0)
}

class OwnProvider : Provider("Example", "1", "made up") {
    init {
        put("Cipher.EXAMPLE", OwnCipher::class.java.name)
    }
}

class OwnCipher : CipherSpi() {
    override fun engineSetMode(mode: String?) = Unit
    override fun engineSetPadding(padding: String?) = Unit
    override fun engineGetBlockSize() = 0
    override fun engineGetOutputSize(inputLen: Int) = Bytes.content.size
    override fun engineGetIV(): ByteArray? = null
    override fun engineGetParameters(): AlgorithmParameters? = null
    override fun engineInit(opmode: Int, key: Key?, random: SecureRandom?) = Unit
    override fun engineInit(opmode: Int, key: Key?, params: AlgorithmParameterSpec?, random: SecureRandom?) = Unit
    override fun engineInit(opmode: Int, key: Key?, params: AlgorithmParameters?, random: SecureRandom?) = Unit
    override fun engineUpdate(input: ByteArray?, inputOffset: Int, inputLen: Int): ByteArray = Bytes.content
    override fun engineUpdate(input: ByteArray?, inputOffset: Int, inputLen: Int, output: ByteArray?, outputOffset: Int) = 0
    override fun engineDoFinal(input: ByteArray?, inputOffset: Int, inputLen: Int): ByteArray = Bytes.content
    override fun engineDoFinal(input: ByteArray?, inputOffset: Int, inputLen: Int, output: ByteArray?, outputOffset: Int) = 0
}

fun referenceFromBytes(): Any? {
    val cipher = Cipher.getInstance("EXAMPLE", OwnProvider())
    cipher.init(Cipher.ENCRYPT_MODE, SecretKeySpec(ByteArray(8), "EXAMPLE"))
    val sealed = SealedObject("anything", cipher)
    cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(ByteArray(8), "EXAMPLE"))
    return (sealed.getObject(cipher) as () -> Any?)()
}
