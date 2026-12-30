package com.lagradost.runtime.loader

import com.lagradost.runtime.loader.stubs.CheckedReferences
import com.lagradost.runtime.loader.stubs.ReflectionStub
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Member
import java.lang.reflect.Method
import kotlin.jvm.internal.CallableReference
import kotlin.jvm.internal.ClassBasedDeclarationContainer
import kotlin.reflect.KCallable
import kotlin.reflect.KClass
import kotlin.reflect.KFunction
import kotlin.reflect.KMutableProperty
import kotlin.reflect.KProperty
import kotlin.reflect.jvm.javaConstructor
import kotlin.reflect.jvm.javaField
import kotlin.reflect.jvm.javaGetter
import kotlin.reflect.jvm.javaMethod
import kotlin.reflect.jvm.javaSetter

/**
 * Whether a plugin may have a Kotlin callable: the answer [ReflectionStub.isReflectionAllowed] gives
 * for the Java members that kotlin-reflect would call for it.
 *
 * The members are judged as kotlin-reflect resolved them, not the class the callable was asked from:
 * a plugin writes the Kotlin metadata of its own classes, so what that says about owners and
 * supertypes proves nothing. Anything that cannot be resolved is refused, except on library classes,
 * whose built-in members (`String.plus`) have no Java member and cannot be called either.
 *
 * Stateless; kotlin-reflect remembers what it resolved.
 */
internal object KotlinCallableJudge {

    /** What kotlin-reflect keeps to itself. When a newer version lacks one, every callable is refused. */
    private object Internals {
        private const val PACKAGE = "kotlin.reflect.jvm.internal."

        val unwrap: Method? = method("UtilKt", "asReflectCallable", Any::class.java)
        val container: Method? = method("ReflectKCallable", "getContainer")
        val methodOwner: Method? = method("KDeclarationContainerImpl", "getMethodOwner")

        private fun method(owner: String, name: String, vararg parameters: Class<*>): Method? = try {
            Class.forName(PACKAGE + owner).getDeclaredMethod(name, *parameters).apply { isAccessible = true }
        } catch (_: ReflectiveOperationException) {
            null
        }
    }

    fun isOpen(callable: KCallable<*>): Boolean {
        if (isPluginObject(callable)) return true
        val real = unwrapped(callable) ?: return callable is CallableReference
        val container = Internals.container?.invoke(real) as? ClassBasedDeclarationContainer ?: return false
        return ownersAreOpen(container) && membersAreOpen(real, container)
    }

    /** Whether the class (or file) of [container] may be reflected on at all; `null` when there is none. */
    fun isOpen(container: ClassBasedDeclarationContainer): Boolean = classOf(container)?.let { isOpen(it) } ?: false

    private fun isOpen(owner: Class<*>, member: String? = null) = ReflectionStub.isReflectionAllowed(owner, member)

    /**
     * A callable the plugin wrote itself runs the plugin's own code, which is guarded already, and a
     * checked reference comes back here once it is looked up.
     */
    private fun isPluginObject(callable: KCallable<*>) = callable is CheckedReferences.Checked ||
        (callable !is CallableReference && callable.javaClass.classLoader is CompatPluginClassLoader)

    /** kotlin-reflect's own object behind a reference or a lazy property; `null` when there is none. */
    private fun unwrapped(callable: KCallable<*>): KCallable<*>? = try {
        Internals.unwrap?.invoke(null, callable) as? KCallable<*>
    } catch (error: InvocationTargetException) {
        throw error.targetException
    }

    /** The members of a file can live in another class (its facade), which its metadata names. */
    private fun ownersAreOpen(container: ClassBasedDeclarationContainer): Boolean {
        val owner = try {
            Internals.methodOwner?.invoke(container) as? Class<*>
        } catch (_: InvocationTargetException) {
            null
        }
        return owner != null && isOpen(owner) && isOpen(container)
    }

    private fun membersAreOpen(callable: KCallable<*>, container: ClassBasedDeclarationContainer): Boolean {
        val members = try {
            membersOf(callable)
        } catch (failure: Throwable) {
            // kotlin-reflect has no common type for "cannot be resolved", and some of it are errors.
            if (failure is VirtualMachineError) throw failure
            emptyList()
        }
        if (members.isEmpty()) return isUnresolvedInLibrary(callable, container)
        return members.all { isOpen(it.declaringClass, if (it is java.lang.reflect.Constructor<*>) "<init>" else it.name) }
    }

    private fun membersOf(callable: KCallable<*>): List<Member> = when (callable) {
        is KProperty.Accessor<*> -> membersOf(callable.property)
        is KFunction<*> -> listOfNotNull(callable.javaMethod, callable.javaConstructor)
        is KProperty<*> -> listOfNotNull(
            callable.javaField,
            callable.javaGetter,
            (callable as? KMutableProperty<*>)?.javaSetter,
        )
        else -> emptyList()
    }

    private fun isUnresolvedInLibrary(callable: KCallable<*>, container: ClassBasedDeclarationContainer): Boolean {
        val owner = classOf(container) ?: return false
        return container is KClass<*> && owner.classLoader !is CompatPluginClassLoader && isOpen(owner, callable.name)
    }

    private fun classOf(container: ClassBasedDeclarationContainer): Class<*>? = try {
        container.jClass
    } catch (_: kotlin.reflect.jvm.internal.KotlinReflectionInternalError) {
        null
    }
}
