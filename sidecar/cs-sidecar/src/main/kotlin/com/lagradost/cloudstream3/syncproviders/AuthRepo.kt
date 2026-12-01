/*
 * Adapted from CloudStream (https://github.com/recloudstream/cloudstream)
 * Upstream file: app/src/main/java/com/lagradost/cloudstream3/syncproviders/AuthRepo.kt
 * Licensed under GNU General Public License v3.0 (GPL-3.0-or-later).
 *
 * Desktop adaptations:
 * - openOAuth2Page() always returns false and never opens a desktop browser.
 * - openOAuth2PageWithToast() logs instead of launching a browser or Android toast.
 * - oauthPayload uses ConcurrentHashMap for thread safety.
 */
package com.lagradost.cloudstream3.syncproviders

import com.lagradost.cloudstream3.ErrorLoadingException
import com.lagradost.cloudstream3.mvvm.logError
import com.lagradost.cloudstream3.mvvm.safe
import com.lagradost.cloudstream3.syncproviders.AccountManager.Companion.NONE_ID
import sidecar.SidecarLog
import java.util.concurrent.ConcurrentHashMap

/** General-purpose repo */
class PlainAuthRepo(api: AuthAPI) : AuthRepo(api)

/** Safe abstraction for AuthAPI that provides both a catching interface and automatic token management. */
abstract class AuthRepo(open val api: AuthAPI) {
    fun isValidRedirectUrl(url: String): Boolean = safe { api.isValidRedirectUrl(url) } ?: false
    val idPrefix: String get() = api.idPrefix
    val name: String get() = api.name
    val icon: Int? get() = api.icon
    val requiresLogin: Boolean get() = api.requiresLogin
    val createAccountUrl: String? get() = api.createAccountUrl
    val hasOAuth2: Boolean get() = api.hasOAuth2
    val hasPin: Boolean get() = api.hasPin
    val hasInApp: Boolean get() = api.hasInApp
    val inAppLoginRequirement: AuthLoginRequirement? get() = api.inAppLoginRequirement
    val isAvailable: Boolean get() = !api.requiresLogin || authUser() != null

    companion object {
        @JvmField
        val `$stable`: Int = 0

        private val oauthPayload = ConcurrentHashMap<String, String>()
    }

    @Throws(Exception::class)
    protected suspend fun freshAuth(): AuthData? {
        val data = authData() ?: return null
        if (data.token.isAccessTokenExpired()) {
            val newToken = api.refreshToken(data.token) ?: return null
            val newAuth = AuthData(user = data.user, token = newToken)
            refreshUser(newAuth)
            return newAuth
        }
        return data
    }

    /** Desktop sidecar does not open browser OAuth flows; always returns false. */
    @Throws(Exception::class)
    fun openOAuth2Page(): Boolean {
        SidecarLog.debug { "AuthRepo.openOAuth2Page ignored on desktop for ${api.name}" }
        return false
    }

    fun openOAuth2PageWithToast() {
        openOAuth2Page()
    }

    suspend fun logout(from: AuthUser) {
        val currentAccounts = AccountManager.accounts(idPrefix)
        val (newAccounts, oldAccounts) = currentAccounts.partition { it.user.id != from.id }
        if (newAccounts.size < currentAccounts.size) {
            AccountManager.updateAccounts(idPrefix, newAccounts.toTypedArray())
            AccountManager.updateAccountsId(idPrefix, 0)
        }

        for (oldAccount in oldAccounts) {
            try {
                api.invalidateToken(oldAccount.token)
            } catch (_: NotImplementedError) {
                // no-op
            } catch (t: Throwable) {
                logError(t)
            }
        }
    }

    fun refreshUser(newAuth: AuthData) {
        val currentAccounts = AccountManager.accounts(idPrefix)
        val newAccounts = currentAccounts.map {
            if (it.user.id == newAuth.user.id) newAuth else it
        }.toTypedArray()
        AccountManager.updateAccounts(idPrefix, newAccounts)
    }

    fun authData(): AuthData? {
        val id = AccountManager.cachedAccountIds[idPrefix] ?: return null
        return AccountManager.cachedAccounts[idPrefix]?.firstOrNull { data -> data.user.id == id }
    }

    fun authToken(): AuthToken? = authData()?.token

    fun authUser(): AuthUser? = authData()?.user

    val accounts: Array<AuthData>
        get() = AccountManager.cachedAccounts[idPrefix] ?: emptyArray()

    var accountId: Int
        get() = AccountManager.cachedAccountIds[idPrefix] ?: NONE_ID
        set(value) {
            AccountManager.updateAccountsId(idPrefix, value)
        }

    @Throws(Exception::class)
    suspend fun pinRequest(): AuthPinData? = api.pinRequest()

    @Throws(Exception::class)
    private suspend fun setupLogin(token: AuthToken): Boolean {
        val user = api.user(token) ?: return false
        val newAccount = AuthData(token = token, user = user)

        val currentAccounts = AccountManager.accounts(idPrefix)
        if (currentAccounts.any { it.user.id == newAccount.user.id }) {
            throw ErrorLoadingException("Already logged into this account")
        }

        val newAccounts = currentAccounts + newAccount
        AccountManager.updateAccounts(idPrefix, newAccounts)
        AccountManager.updateAccountsId(idPrefix, user.id)
        if (this is SyncRepo) {
            requireLibraryRefresh = true
        }
        return true
    }

    @Throws(Exception::class)
    suspend fun login(form: AuthLoginResponse): Boolean {
        return setupLogin(api.login(form) ?: return false)
    }

    @Throws(Exception::class)
    suspend fun login(payload: AuthPinData): Boolean {
        return setupLogin(api.login(payload) ?: return false)
    }

    @Throws(Exception::class)
    suspend fun login(redirectUrl: String): Boolean {
        return setupLogin(
            api.login(redirectUrl, oauthPayload[api.idPrefix]) ?: return false,
        )
    }
}
