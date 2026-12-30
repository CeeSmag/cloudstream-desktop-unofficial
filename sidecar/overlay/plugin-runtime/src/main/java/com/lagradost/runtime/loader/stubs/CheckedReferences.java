package com.lagradost.runtime.loader.stubs;

import kotlin.reflect.KCallable;
import kotlin.reflect.KDeclarationContainer;

/**
 * Kotlin's reference classes, one for one, with one difference: the member a reference stands for is
 * judged by {@link KotlinReflectionStub#checked} when it is looked up. Everything done with a
 * reference by reflection goes through that lookup, in plugin code and in libraries alike, whatever
 * owner, name or signature a subclass claims. Calling a reference as a function needs no lookup.
 *
 * <p>The transformer puts these in the place of the library's classes (CheckedReferenceVisitor), so
 * every public constructor of theirs is here; a test compares them. In Java, as the originals.
 */
@SuppressWarnings({"rawtypes", "unused"})
public final class CheckedReferences {

    private CheckedReferences() {}

    /** Marks a reference that judges itself. Only a plugin's own object could claim it wrongly, which gains nothing. */
    public interface Checked {}

    public static class FunctionReference extends kotlin.jvm.internal.FunctionReference implements Checked {
        public FunctionReference(int arity) {
            super(arity);
        }

        public FunctionReference(int arity, Object receiver) {
            super(arity, receiver);
        }

        public FunctionReference(int arity, Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(arity, receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class FunctionReferenceImpl extends kotlin.jvm.internal.FunctionReferenceImpl implements Checked {
        public FunctionReferenceImpl(int arity, KDeclarationContainer owner, String name, String signature) {
            super(arity, owner, name, signature);
        }

        public FunctionReferenceImpl(int arity, Class<?> owner, String name, String signature, int flags) {
            super(arity, owner, name, signature, flags);
        }

        public FunctionReferenceImpl(int arity, Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(arity, receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class FunInterfaceConstructorReference extends kotlin.jvm.internal.FunInterfaceConstructorReference implements Checked {
        public FunInterfaceConstructorReference(Class<?> funInterface) {
            super(funInterface);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public abstract static class PropertyReference0 extends kotlin.jvm.internal.PropertyReference0 implements Checked {
        public PropertyReference0() {
            super();
        }

        public PropertyReference0(Object receiver) {
            super(receiver);
        }

        public PropertyReference0(Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class PropertyReference0Impl extends kotlin.jvm.internal.PropertyReference0Impl implements Checked {
        public PropertyReference0Impl(KDeclarationContainer owner, String name, String signature) {
            super(owner, name, signature);
        }

        public PropertyReference0Impl(Class<?> owner, String name, String signature, int flags) {
            super(owner, name, signature, flags);
        }

        public PropertyReference0Impl(Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public abstract static class PropertyReference1 extends kotlin.jvm.internal.PropertyReference1 implements Checked {
        public PropertyReference1() {
            super();
        }

        public PropertyReference1(Object receiver) {
            super(receiver);
        }

        public PropertyReference1(Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class PropertyReference1Impl extends kotlin.jvm.internal.PropertyReference1Impl implements Checked {
        public PropertyReference1Impl(KDeclarationContainer owner, String name, String signature) {
            super(owner, name, signature);
        }

        public PropertyReference1Impl(Class<?> owner, String name, String signature, int flags) {
            super(owner, name, signature, flags);
        }

        public PropertyReference1Impl(Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public abstract static class PropertyReference2 extends kotlin.jvm.internal.PropertyReference2 implements Checked {
        public PropertyReference2() {
            super();
        }

        public PropertyReference2(Class<?> owner, String name, String signature, int flags) {
            super(owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class PropertyReference2Impl extends kotlin.jvm.internal.PropertyReference2Impl implements Checked {
        public PropertyReference2Impl(KDeclarationContainer owner, String name, String signature) {
            super(owner, name, signature);
        }

        public PropertyReference2Impl(Class<?> owner, String name, String signature, int flags) {
            super(owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public abstract static class MutablePropertyReference0 extends kotlin.jvm.internal.MutablePropertyReference0 implements Checked {
        public MutablePropertyReference0() {
            super();
        }

        public MutablePropertyReference0(Object receiver) {
            super(receiver);
        }

        public MutablePropertyReference0(Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class MutablePropertyReference0Impl extends kotlin.jvm.internal.MutablePropertyReference0Impl implements Checked {
        public MutablePropertyReference0Impl(KDeclarationContainer owner, String name, String signature) {
            super(owner, name, signature);
        }

        public MutablePropertyReference0Impl(Class<?> owner, String name, String signature, int flags) {
            super(owner, name, signature, flags);
        }

        public MutablePropertyReference0Impl(Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public abstract static class MutablePropertyReference1 extends kotlin.jvm.internal.MutablePropertyReference1 implements Checked {
        public MutablePropertyReference1() {
            super();
        }

        public MutablePropertyReference1(Object receiver) {
            super(receiver);
        }

        public MutablePropertyReference1(Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class MutablePropertyReference1Impl extends kotlin.jvm.internal.MutablePropertyReference1Impl implements Checked {
        public MutablePropertyReference1Impl(KDeclarationContainer owner, String name, String signature) {
            super(owner, name, signature);
        }

        public MutablePropertyReference1Impl(Class<?> owner, String name, String signature, int flags) {
            super(owner, name, signature, flags);
        }

        public MutablePropertyReference1Impl(Object receiver, Class<?> owner, String name, String signature, int flags) {
            super(receiver, owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public abstract static class MutablePropertyReference2 extends kotlin.jvm.internal.MutablePropertyReference2 implements Checked {
        public MutablePropertyReference2() {
            super();
        }

        public MutablePropertyReference2(Class<?> owner, String name, String signature, int flags) {
            super(owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class MutablePropertyReference2Impl extends kotlin.jvm.internal.MutablePropertyReference2Impl implements Checked {
        public MutablePropertyReference2Impl(KDeclarationContainer owner, String name, String signature) {
            super(owner, name, signature);
        }

        public MutablePropertyReference2Impl(Class<?> owner, String name, String signature, int flags) {
            super(owner, name, signature, flags);
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class LocalVariableReference extends kotlin.jvm.internal.LocalVariableReference implements Checked {
        public LocalVariableReference() {
            super();
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

    public static class MutableLocalVariableReference extends kotlin.jvm.internal.MutableLocalVariableReference implements Checked {
        public MutableLocalVariableReference() {
            super();
        }

        @Override
        protected final KCallable computeReflected() {
            return KotlinReflectionStub.checked(super.computeReflected());
        }
    }

}
