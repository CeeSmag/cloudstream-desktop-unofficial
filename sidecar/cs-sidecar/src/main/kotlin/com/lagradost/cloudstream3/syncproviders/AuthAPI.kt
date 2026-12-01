/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/syncproviders/AuthAPI.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - Removed kotlinx.serialization annotations (cs-sidecar uses Jackson with @JsonProperty).
 * - Added Compose $stable companion fields for plugins compiled with Compose stability checks.
 */
package com.lagradost.cloudstream3.syncproviders

import com.fasterxml.jackson.annotation.JsonAlias
import com.fasterxml.jackson.annotation.JsonProperty
import com.lagradost.cloudstream3.APIHolder
import com.lagradost.cloudstream3.APIHolder.unixTime
import com.lagradost.cloudstream3.APIHolder.unixTimeMS
import com.lagradost.cloudstream3.base64Encode
import com.lagradost.cloudstream3.splitUrlParameters
import com.lagradost.cloudstream3.syncproviders.AccountManager.Companion.APP_STRING
import java.security.SecureRandom

data class AuthLoginPage(
    val url: String,
    val payload: String? = null,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

data class AuthToken(
    @JsonProperty("accessToken") val accessToken: String? = null,
    @JsonProperty("refreshToken") val refreshToken: String? = null,
    @JsonProperty("accessTokenLifetime") val accessTokenLifetime: Long? = null,
    @JsonProperty("refreshTokenLifetime") val refreshTokenLifetime: Long? = null,
    @JsonProperty("payload") val payload: String? = null,
) {
    fun isAccessTokenExpired(marginSec: Long = 10L): Boolean =
        accessTokenLifetime != null && unixTime + marginSec >= accessTokenLifetime

    fun isRefreshTokenExpired(marginSec: Long = 10L): Boolean =
        refreshTokenLifetime != null && unixTime + marginSec >= refreshTokenLifetime

    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

data class AuthUser(
    @JsonProperty("name") val name: String?,
    @JsonProperty("id") val id: Int,
    @JsonProperty("profilePicture") val profilePicture: String? = null,
    @JsonProperty("profilePictureHeaders")
    @JsonAlias("profilePictureHeader")
    val profilePictureHeaders: Map<String, String>? = null,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

data class AuthData(
    @JsonProperty("user") val user: AuthUser,
    @JsonProperty("token") val token: AuthToken,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

data class AuthPinData(
    val deviceCode: String,
    val userCode: String,
    val verificationUrl: String,
    val expiresIn: Int,
    val interval: Int,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

data class AuthLoginRequirement(
    val password: Boolean = false,
    val username: Boolean = false,
    val email: Boolean = false,
    val server: Boolean = false,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

data class AuthLoginResponse(
    @JsonProperty("password") val password: String?,
    @JsonProperty("username") val username: String?,
    @JsonProperty("email") val email: String?,
    @JsonProperty("server") val server: String?,
) {
    companion object {
        @JvmField
        val `$stable`: Int = 0
    }
}

/** Stateless Authentication class used for all personalized content. */
abstract class AuthAPI {
    open val name: String = "NONE"
    open val idPrefix: String = "NONE"
    open val icon: Int? = null
    open val requiresLogin: Boolean = true
    open val createAccountUrl: String? = null
    open val redirectUrlIdentifier: String? = null
    open val hasOAuth2: Boolean = false
    open val hasPin: Boolean = false
    open val hasInApp: Boolean = false
    open val inAppLoginRequirement: AuthLoginRequirement? = null

    companion object {
        @JvmField
        val `$stable`: Int = 0

        @Deprecated(
            message = "Use APIHolder.unixTime instead",
            replaceWith = ReplaceWith(
                expression = "APIHolder.unixTime",
                imports = ["com.lagradost.cloudstream3.APIHolder"],
            ),
            level = DeprecationLevel.WARNING,
        )
        val unixTime: Long
            get() = APIHolder.unixTime

        @Deprecated(
            message = "Use APIHolder.unixTimeMS instead",
            replaceWith = ReplaceWith(
                expression = "unixTimeMS",
                imports = ["com.lagradost.cloudstream3.APIHolder.unixTimeMS"],
            ),
            level = DeprecationLevel.WARNING,
        )
        val unixTimeMs: Long
            get() = unixTimeMS

        @OptIn(com.lagradost.cloudstream3.Prerelease::class)
        fun splitRedirectUrl(redirectUrl: String): Map<String, String> {
            return splitUrlParameters(
                redirectUrl.replace(APP_STRING, "https").replace("/#", "?"),
            )
        }

        fun generateCodeVerifier(): String {
            val secureRandom = SecureRandom()
            val codeVerifierBytes = ByteArray(96)
            secureRandom.nextBytes(codeVerifierBytes)
            return base64Encode(codeVerifierBytes).trimEnd('=')
                .replace("+", "-").replace("/", "_").replace("\n", "")
        }
    }

    @Throws(Exception::class)
    open fun isValidRedirectUrl(url: String): Boolean =
        redirectUrlIdentifier != null && url.contains("/$redirectUrlIdentifier")

    @Throws(Exception::class)
    open suspend fun login(redirectUrl: String, payload: String?): AuthToken? =
        throw NotImplementedError()

    @Throws(Exception::class)
    open fun loginRequest(): AuthLoginPage? = throw NotImplementedError()

    @Throws(Exception::class)
    open suspend fun pinRequest(): AuthPinData? = throw NotImplementedError()

    @Throws(Exception::class)
    open suspend fun refreshToken(token: AuthToken): AuthToken? = throw NotImplementedError()

    @Throws(Exception::class)
    open suspend fun login(payload: AuthPinData): AuthToken? = throw NotImplementedError()

    @Throws(Exception::class)
    open suspend fun login(form: AuthLoginResponse): AuthToken? = throw NotImplementedError()

    @Throws(Exception::class)
    open suspend fun user(token: AuthToken?): AuthUser? = throw NotImplementedError()

    @Throws(Exception::class)
    open suspend fun invalidateToken(token: AuthToken): Nothing = throw NotImplementedError()

    @Throws(Exception::class)
    @Deprecated("Please use the new API for AuthAPI", level = DeprecationLevel.ERROR)
    fun toRepo(): AuthRepo = when (this) {
        is SubtitleAPI -> SubtitleRepo(this)
        is SyncAPI -> SyncRepo(this)
        else -> throw NotImplementedError("Unknown inheritance from AuthAPI")
    }

    @Suppress("DEPRECATION_ERROR")
    @Deprecated("Please use the new API for AuthAPI", level = DeprecationLevel.ERROR)
    fun loginInfo(): LoginInfo? {
        return this.toRepo().authUser()?.let { user ->
            LoginInfo(
                profilePicture = user.profilePicture,
                name = user.name,
                accountIndex = -1,
            )
        }
    }

    @Deprecated("Please use the new API for AuthAPI", level = DeprecationLevel.ERROR)
    suspend fun getPersonalLibrary(): SyncAPI.LibraryMetadata? {
        @Suppress("DEPRECATION_ERROR")
        return (this.toRepo() as? SyncRepo)?.library()?.getOrThrow()
    }

    @Deprecated("Please use the new API for AuthAPI", level = DeprecationLevel.ERROR)
    class LoginInfo(
        val profilePicture: String? = null,
        val name: String?,
        val accountIndex: Int,
    )
}
