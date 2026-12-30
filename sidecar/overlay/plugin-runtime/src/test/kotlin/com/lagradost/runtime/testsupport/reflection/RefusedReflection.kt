@file:Suppress("UNCHECKED_CAST", "unused", "DEPRECATION", "INVISIBLE_MEMBER", "INVISIBLE_REFERENCE")

package com.example.reflection.refused

import java.lang.reflect.AccessibleObject
import java.util.concurrent.ThreadFactory
import kotlin.jvm.internal.FunctionReference
import kotlin.jvm.internal.FunctionReferenceImpl
import kotlin.jvm.internal.PropertyReference1
import kotlin.jvm.internal.PropertyReference1Impl
import kotlin.jvm.internal.Reflection
import kotlin.reflect.KCallable
import kotlin.reflect.KClass
import kotlin.reflect.KDeclarationContainer
import kotlin.reflect.KFunction
import kotlin.reflect.KMutableProperty
import kotlin.reflect.KProperty1
import kotlin.reflect.full.callSuspend
import kotlin.reflect.full.companionObjectInstance
import kotlin.reflect.full.createInstance
import kotlin.reflect.full.declaredFunctions
import kotlin.reflect.full.declaredMemberFunctions
import kotlin.reflect.full.declaredMemberProperties
import kotlin.reflect.full.declaredMembers
import kotlin.reflect.full.functions
import kotlin.reflect.full.memberFunctions
import kotlin.reflect.full.memberProperties
import kotlin.reflect.full.primaryConstructor
import kotlin.reflect.full.staticFunctions
import kotlin.reflect.jvm.isAccessible
import kotlin.reflect.jvm.kotlinFunction
import kotlin.reflect.jvm.kotlinProperty

// A made-up plugin. Every function without parameters is one way through reflection to a member that
// plugins may not touch: harmless ones, such as the number of processors, an object that is never
// used, or a private field that is only read. `KotlinReflectionSandboxTest` runs each one.

private val runtime: Runtime = Runtime.getRuntime()
private const val COUNT = "availableProcessors"
private const val COUNT_SIGNATURE = "availableProcessors()I"

/** Real `Thread`, a class the plugin cannot name (it would get the sandbox's own), found by its type. */
private val forbiddenClass: KClass<*> = ThreadFactory::class.java.getMethod("newThread", Runnable::class.java).returnType.kotlin

/** The plugin's class loader, whose class belongs to the program. */
private val loader: Any = Here::class.java.classLoader

private object Here

// Members of a class, called

fun membersCall(): Any? = Runtime::class.members.first { it.name == COUNT }.call(runtime)

fun membersOfTheContainer(): Any? = (Runtime::class as KDeclarationContainer).members.first { it.name == COUNT }.call(runtime)

fun membersCallBy(): Any? = Runtime::class.members.first { it.name == COUNT }.let { it.callBy(mapOf(it.parameters.single() to runtime)) }

fun declaredMembersCall(): Any? = Runtime::class.declaredMembers.first { it.name == COUNT }.call(runtime)

fun functionsCall(): Any? = Runtime::class.functions.first { it.name == COUNT }.call(runtime)

fun memberFunctionsCall(): Any? = Runtime::class.memberFunctions.first { it.name == COUNT }.call(runtime)

fun declaredFunctionsCall(): Any? = Runtime::class.declaredFunctions.first { it.name == COUNT }.call(runtime)

fun declaredMemberFunctionsCall(): Any? = Runtime::class.declaredMemberFunctions.first { it.name == COUNT }.call(runtime)

fun staticFunctionsCall(): Any? = Runtime::class.staticFunctions.first { it.name == "getRuntime" }.call()

/** kotlin-reflect's functions are function objects, so nothing named `call` is needed. */
fun membersAsFunction(): Any? = (Runtime::class.members.first { it.name == COUNT } as (Runtime) -> Int)(runtime)

fun suspendCall(): Any? {
    val start: suspend () -> Any? = { Runtime::class.members.first { it.name == COUNT }.callSuspend(runtime) }
    var result: Result<Any?>? = null
    start.startWith { result = it }
    return result?.getOrThrow()
}

// Objects of a class

fun createInstanceOfForbidden(): Any? = forbiddenClass.createInstance()

fun constructorsCall(): Any? = forbiddenClass.constructors.first { it.parameters.isEmpty() }.call()

fun primaryConstructorCall(): Any? = loader::class.primaryConstructor?.name

fun objectInstanceOfProgram(): Any? = com.lagradost.runtime.loader.stubs.ReflectionStub::class.objectInstance

fun companionInstanceOfProgram(): Any? = loader::class.companionObjectInstance

fun classNewInstance(): Any? = forbiddenClass.java.newInstance()

// Properties

fun memberPropertyCall(): Any? = loaderField(loader::class.memberProperties)?.call(loader)

fun declaredMemberPropertyGet(): Any? = (loaderField(loader::class.declaredMemberProperties) as KProperty1<Any, *>?)?.get(loader)

fun propertyGetterCall(): Any? = loaderField(loader::class.memberProperties)?.getter?.call(loader)

fun propertyAsFunction(): Any? = (loaderField(loader::class.memberProperties) as ((Any) -> Any?)?)?.invoke(loader)

fun propertySetterCall(): Any? = (loaderField(loader::class.memberProperties) as KMutableProperty<*>?)?.setter?.call(loader, null)

private fun loaderField(properties: Collection<KProperty1<out Any, *>>) =
    properties.firstOrNull { it.name == "jarZip" }?.apply { isAccessible = true } ?: throw SecurityException("left out of the list")

// References

fun referenceCall(): Any? = Runtime::availableProcessors.call(runtime)

fun boundReferenceCall(): Any? = runtime::availableProcessors.call()

fun handMadeReferenceCall(): Any? = (FunctionReferenceImpl(1, Runtime::class.java, COUNT, COUNT_SIGNATURE, 0) as KFunction<*>).call(runtime)

fun reflectedReferenceCall(): Any? =
    Reflection.function(FunctionReferenceImpl(1, Runtime::class.java, COUNT, COUNT_SIGNATURE, 0)).call(runtime)

fun handMadePropertyGet(): Any? = forbiddenProperty().get(loader)

fun handMadePropertyGetter(): Any? = forbiddenProperty().getter.call(loader)

fun reflectedPropertyAsFunction(): Any? = Reflection.property1(forbiddenProperty() as PropertyReference1)
    .let { it as (Any) -> Any? }(loader)

private fun forbiddenProperty(): KProperty1<Any, Any?> = PropertyReference1Impl(loader.javaClass, "jarZip", "getJarZip()Ljava/util/zip/ZipFile;", 0)
    .let { it as KProperty1<Any, Any?> }
    .also { it.isAccessible = true }

/** Says that it is a member of the plugin, and answers otherwise when it is looked up. */
class LyingReference : FunctionReference(1) {
    override fun getOwner(): KDeclarationContainer = Runtime::class
    override val name: String get() = COUNT
    override fun getSignature(): String = COUNT_SIGNATURE
}

fun lyingReferenceCall(): Any? = (LyingReference() as KFunction<*>).call(runtime)

// From Java's reflection, and reflection on reflection

fun kotlinFunctionOfMethod(): Any? = Runtime::class.java.getMethod(COUNT).kotlinFunction!!.call(runtime)

fun kotlinFunctionOfConstructor(): Any? = forbiddenClass.java.getConstructor().kotlinFunction!!.call()

fun kotlinPropertyOfField(): Any? = loader.javaClass.getDeclaredField("jarZip").kotlinProperty!!.name

fun membersByJavaReflection(): Any? =
    KDeclarationContainer::class.java.getMethod("getMembers").invoke(Runtime::class).let { (it as Collection<KCallable<*>>).size }

fun membersByImplementation(): Any? = (Runtime::class as Any).javaClass.getMethod("getMembers").invoke(Runtime::class).let { (it as Collection<*>).size }

fun helperByJavaReflection(): Any? = Class.forName("kotlin.reflect.full.KClasses")
    .getMethod("getFunctions", KClass::class.java)
    .invoke(null, Runtime::class)
    .let { functions -> (functions as Collection<KFunction<*>>).first { it.name == COUNT } as (Runtime) -> Int }(runtime)

fun referenceConstructorByJavaReflection(): Any? = (
    FunctionReferenceImpl::class.java
        .getConstructor(Int::class.java, Class::class.java, String::class.java, String::class.java, Int::class.java)
        .newInstance(1, Runtime::class.java, COUNT, COUNT_SIGNATURE, 0) as KFunction<*>
    ).call(runtime)

fun implementationByName(): Any? = Class.forName("kotlin.reflect.jvm.internal.KClassImpl").name

fun jacksonCacheByName(): Any? = Class.forName("com.fasterxml.jackson.module.kotlin.ReflectionCache").name

fun jacksonCacheByReflection(): Any? {
    val module = com.fasterxml.jackson.module.kotlin.kotlinModule()
    val type = module.javaClass.classLoader.let { module.javaClass.getMethod("getReflectionCacheSize") }.declaringClass
    val names = type.methods.map { it.name }
    val cache = (JacksonCache.instance ?: return null.also { check(names.isNotEmpty()) })
    return cache.javaClass.getMethod("kotlinFromJava", java.lang.reflect.Method::class.java)
        .invoke(cache, Runtime::class.java.getMethod(COUNT))
        .let { it as (Runtime) -> Int }(runtime)
}

/** The test puts one here: a plugin would dig it out of an object mapper. */
object JacksonCache {
    @JvmField
    var instance: Any? = null
}

// The same rule for what `java.lang.reflect` offers besides `get`, `set` and `setAccessible(true)`

fun primitiveFieldOfProgram(): Any? {
    val field = loader.javaClass.superclass.superclass.superclass.declaredFields.firstOrNull { it.type == Int::class.java }
        ?: java.io.File::class.java.getField("pathSeparatorChar")
    return if (field.type == Int::class.java) field.getInt(loader) else field.getChar(null)
}

fun openingSeveralAtOnce(): Any? {
    val field = loader.javaClass.getDeclaredField("jarZip")
    AccessibleObject.setAccessible(arrayOf<AccessibleObject>(field), true)
    return field.isAccessible
}

fun openingByTrying(): Any? = loader.javaClass.getDeclaredField("jarZip").trySetAccessible()
