package com.lagradost.runtime.loader.stubs

import com.lagradost.common.logging.AppLogger
import com.lagradost.runtime.loader.KotlinCallableJudge
import com.lagradost.runtime.loader.PluginTrust
import java.lang.reflect.Constructor
import java.lang.reflect.Field
import java.lang.reflect.Method
import kotlin.jvm.internal.ClassBasedDeclarationContainer
import kotlin.jvm.internal.FunctionReference
import kotlin.jvm.internal.MutablePropertyReference0
import kotlin.jvm.internal.MutablePropertyReference1
import kotlin.jvm.internal.MutablePropertyReference2
import kotlin.jvm.internal.PropertyReference0
import kotlin.jvm.internal.PropertyReference1
import kotlin.jvm.internal.PropertyReference2
import kotlin.reflect.KCallable
import kotlin.reflect.KClass
import kotlin.reflect.KDeclarationContainer
import kotlin.reflect.KFunction
import kotlin.reflect.KMutableProperty
import kotlin.reflect.KMutableProperty0
import kotlin.reflect.KMutableProperty1
import kotlin.reflect.KMutableProperty2
import kotlin.reflect.KParameter
import kotlin.reflect.KProperty
import kotlin.reflect.KProperty0
import kotlin.reflect.KProperty1
import kotlin.reflect.KProperty2
import kotlin.reflect.full.callSuspend
import kotlin.reflect.full.callSuspendBy
import kotlin.reflect.full.companionObject
import kotlin.reflect.full.companionObjectInstance
import kotlin.reflect.full.createInstance
import kotlin.reflect.full.declaredFunctions
import kotlin.reflect.full.declaredMemberExtensionFunctions
import kotlin.reflect.full.declaredMemberExtensionProperties
import kotlin.reflect.full.declaredMemberFunctions
import kotlin.reflect.full.declaredMemberProperties
import kotlin.reflect.full.declaredMembers
import kotlin.reflect.full.functions
import kotlin.reflect.full.getExtensionDelegate
import kotlin.reflect.full.memberExtensionFunctions
import kotlin.reflect.full.memberExtensionProperties
import kotlin.reflect.full.memberFunctions
import kotlin.reflect.full.memberProperties
import kotlin.reflect.full.primaryConstructor
import kotlin.reflect.full.staticFunctions
import kotlin.reflect.full.staticProperties
import kotlin.reflect.jvm.isAccessible
import kotlin.reflect.jvm.kotlinFunction
import kotlin.reflect.jvm.kotlinProperty

/**
 * Stands where plugin code obtains, opens or calls a member through Kotlin's reflection
 * (`KotlinReflectionPolicy`), as [ReflectionStub] does for `java.lang.reflect` and by its rule.
 *
 * A forbidden class is refused; lists leave out the members that are refused, so that an ordinary
 * class with one such member can still be read. What leaves here is judged, because kotlin-reflect's
 * callables can be called as plain functions. For a trusted plugin nothing is refused.
 *
 * The JVM names and descriptors are the ones in the policy's table; a test compares them.
 */
@Suppress("TooManyFunctions")
object KotlinReflectionStub {

    // Members of a class

    @JvmStatic
    fun getMembers(container: KDeclarationContainer): Collection<KCallable<*>> = listed(container) { it.members }

    @JvmStatic
    fun getConstructors(owner: KClass<*>): Collection<KFunction<*>> = listed(owner) { it.constructors }

    @JvmStatic
    fun getObjectInstance(owner: KClass<*>): Any? {
        requireInstance(owner)
        return owner.objectInstance
    }

    @JvmStatic
    fun getPrimaryConstructor(owner: KClass<*>): KFunction<*>? {
        requireOpen(owner)
        return owner.primaryConstructor?.let(::checked)
    }

    @JvmStatic
    fun getCompanionObjectInstance(owner: KClass<*>): Any? {
        requireOpen(owner)
        owner.companionObject?.let(::requireInstance)
        return owner.companionObjectInstance
    }

    /** As the library does, through a constructor whose parameters are all optional. */
    @JvmStatic
    fun createInstance(owner: KClass<*>): Any {
        requireOpen(owner)
        owner.constructors.singleOrNull { it.parameters.all(KParameter::isOptional) }?.let(::checked)
        return owner.createInstance()
    }

    @JvmStatic
    fun getDeclaredMembers(owner: KClass<*>): Collection<KCallable<*>> = listed(owner) { it.declaredMembers }

    @JvmStatic
    fun getFunctions(owner: KClass<*>): Collection<KFunction<*>> = listed(owner) { it.functions }

    @JvmStatic
    fun getStaticFunctions(owner: KClass<*>): Collection<KFunction<*>> = listed(owner) { it.staticFunctions }

    @JvmStatic
    fun getMemberFunctions(owner: KClass<*>): Collection<KFunction<*>> = listed(owner) { it.memberFunctions }

    @JvmStatic
    fun getMemberExtensionFunctions(owner: KClass<*>): Collection<KFunction<*>> = listed(owner) { it.memberExtensionFunctions }

    @JvmStatic
    fun getDeclaredFunctions(owner: KClass<*>): Collection<KFunction<*>> = listed(owner) { it.declaredFunctions }

    @JvmStatic
    fun getDeclaredMemberFunctions(owner: KClass<*>): Collection<KFunction<*>> = listed(owner) { it.declaredMemberFunctions }

    @JvmStatic
    fun getDeclaredMemberExtensionFunctions(owner: KClass<*>): Collection<KFunction<*>> =
        listed(owner) { it.declaredMemberExtensionFunctions }

    @JvmStatic
    fun getStaticProperties(owner: KClass<*>): Collection<KProperty0<*>> = listed(owner) { it.staticProperties }

    @JvmStatic
    fun <T : Any> getMemberProperties(owner: KClass<T>): Collection<KProperty1<T, *>> = listed(owner) { owner.memberProperties }

    @JvmStatic
    fun <T : Any> getMemberExtensionProperties(owner: KClass<T>): Collection<KProperty2<T, *, *>> =
        listed(owner) { owner.memberExtensionProperties }

    @JvmStatic
    fun <T : Any> getDeclaredMemberProperties(owner: KClass<T>): Collection<KProperty1<T, *>> =
        listed(owner) { owner.declaredMemberProperties }

    @JvmStatic
    fun <T : Any> getDeclaredMemberExtensionProperties(owner: KClass<T>): Collection<KProperty2<T, *, *>> =
        listed(owner) { owner.declaredMemberExtensionProperties }

    // Calls

    @JvmStatic
    fun call(callable: KCallable<*>, arguments: Array<Any?>): Any? = checked(callable).call(*arguments)

    @JvmStatic
    fun callBy(callable: KCallable<*>, arguments: Map<KParameter, Any?>): Any? = checked(callable).callBy(arguments)

    @JvmStatic
    suspend fun callSuspend(callable: KCallable<*>, arguments: Array<Any?>): Any? = checked(callable).callSuspend(*arguments)

    @JvmStatic
    suspend fun callSuspendBy(callable: KCallable<*>, arguments: Map<KParameter, Any?>): Any? =
        checked(callable).callSuspendBy(arguments)

    @JvmStatic
    fun setAccessible(callable: KCallable<*>, flag: Boolean) {
        checked(callable).isAccessible = flag
    }

    // Properties

    @JvmStatic
    fun get(property: KProperty0<*>): Any? = checked(property).get()

    @JvmStatic
    fun get(property: KProperty1<Any?, *>, receiver: Any?): Any? = checked(property).get(receiver)

    @JvmStatic
    fun get(property: KProperty2<Any?, Any?, *>, first: Any?, second: Any?): Any? = checked(property).get(first, second)

    @JvmStatic
    fun invoke(property: KProperty0<*>): Any? = checked(property).invoke()

    @JvmStatic
    fun invoke(property: KProperty1<Any?, *>, receiver: Any?): Any? = checked(property).invoke(receiver)

    @JvmStatic
    fun invoke(property: KProperty2<Any?, Any?, *>, first: Any?, second: Any?): Any? = checked(property).invoke(first, second)

    @JvmStatic
    fun getDelegate(property: KProperty0<*>): Any? = checked(property).getDelegate()

    @JvmStatic
    fun getDelegate(property: KProperty1<Any?, *>, receiver: Any?): Any? = checked(property).getDelegate(receiver)

    @JvmStatic
    fun getDelegate(property: KProperty2<Any?, Any?, *>, first: Any?, second: Any?): Any? =
        checked(property).getDelegate(first, second)

    @JvmStatic
    fun getExtensionDelegate(property: KProperty1<Any?, *>): Any? = checked(property).getExtensionDelegate()

    @JvmStatic
    fun getExtensionDelegate(property: KProperty2<Any?, Any?, *>, receiver: Any?): Any? =
        checked(property).getExtensionDelegate(receiver)

    @JvmStatic
    fun getGetter(property: KProperty<*>): KProperty.Getter<*> = checked(property).getter

    @JvmStatic
    fun getGetter(property: KProperty0<*>): KProperty0.Getter<*> = checked(property).getter

    @JvmStatic
    fun getGetter(property: KProperty1<*, *>): KProperty1.Getter<*, *> = checked(property).getter

    @JvmStatic
    fun getGetter(property: KProperty2<*, *, *>): KProperty2.Getter<*, *, *> = checked(property).getter

    @JvmStatic
    fun getSetter(property: KMutableProperty<*>): KMutableProperty.Setter<*> = checked(property).setter

    @JvmStatic
    fun getSetter(property: KMutableProperty0<*>): KMutableProperty0.Setter<*> = checked(property).setter

    @JvmStatic
    fun getSetter(property: KMutableProperty1<*, *>): KMutableProperty1.Setter<*, *> = checked(property).setter

    @JvmStatic
    fun getSetter(property: KMutableProperty2<*, *, *>): KMutableProperty2.Setter<*, *, *> = checked(property).setter

    @JvmStatic
    fun set(property: KMutableProperty0<Any?>, value: Any?) = checked(property).set(value)

    @JvmStatic
    fun set(property: KMutableProperty1<Any?, Any?>, receiver: Any?, value: Any?) = checked(property).set(receiver, value)

    @JvmStatic
    fun set(property: KMutableProperty2<Any?, Any?, Any?>, first: Any?, second: Any?, value: Any?) =
        checked(property).set(first, second, value)

    // From Java's reflection to Kotlin's

    @JvmStatic
    fun getKotlinProperty(field: Field): KProperty<*>? = field.kotlinProperty?.let(::checked)

    @JvmStatic
    fun getKotlinFunction(method: Method): KFunction<*>? = method.kotlinFunction?.let(::checked)

    @JvmStatic
    fun getKotlinFunction(constructor: Constructor<*>): KFunction<*>? = constructor.kotlinFunction?.let(::checked)

    // References: `Foo::bar` and the properties behind `by`. The object the plugin made is as good as
    // the library's description of it, and is judged once somebody uses it for reflection (CheckedReferences).

    @JvmStatic
    fun function(reference: FunctionReference): KFunction<*> = reference

    @JvmStatic
    fun property0(reference: PropertyReference0): KProperty0<*> = reference

    @JvmStatic
    fun property1(reference: PropertyReference1): KProperty1<*, *> = reference

    @JvmStatic
    fun property2(reference: PropertyReference2): KProperty2<*, *, *> = reference

    @JvmStatic
    fun mutableProperty0(reference: MutablePropertyReference0): KMutableProperty0<*> = reference

    @JvmStatic
    fun mutableProperty1(reference: MutablePropertyReference1): KMutableProperty1<*, *> = reference

    @JvmStatic
    fun mutableProperty2(reference: MutablePropertyReference2): KMutableProperty2<*, *, *> = reference

    /** [callable] itself, when the plugin may have it. */
    @JvmStatic
    fun <T : KCallable<*>> checked(callable: T): T {
        if (!KotlinCallableJudge.isOpen(callable) && !PluginTrust.callerIsTrusted()) refuse(callable.name)
        return callable
    }

    private inline fun <C : KDeclarationContainer, T : KCallable<*>> listed(owner: C, members: (C) -> Collection<T>): Collection<T> {
        requireOpen(owner)
        val all = members(owner)
        val open = all.filter(KotlinCallableJudge::isOpen)
        return if (open.size == all.size || PluginTrust.callerIsTrusted()) all else open
    }

    private fun requireOpen(owner: KDeclarationContainer) {
        if (owner !is ClassBasedDeclarationContainer || KotlinCallableJudge.isOpen(owner)) return
        if (!PluginTrust.callerIsTrusted()) refuse(owner.jClass.name)
    }

    /** The one instance of an `object` is kept by itself, that of a companion by the class around it. */
    private fun requireInstance(owner: KClass<*>) {
        requireOpen(owner)
        (owner as? ClassBasedDeclarationContainer)?.jClass?.enclosingClass?.let { requireOpen(it.kotlin) }
    }

    private fun refuse(what: String): Nothing {
        AppLogger.w("Plugin Security: Blocked Kotlin reflection on $what")
        throw SecurityException("Plugin Security: Kotlin reflection on $what is blocked by Default Deny policy.")
    }
}
