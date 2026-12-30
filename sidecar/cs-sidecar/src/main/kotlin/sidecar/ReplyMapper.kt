package sidecar

import com.fasterxml.jackson.annotation.JsonProperty
import com.fasterxml.jackson.databind.AnnotationIntrospector
import com.fasterxml.jackson.databind.ObjectMapper
import com.fasterxml.jackson.databind.introspect.AnnotatedMember
import com.fasterxml.jackson.databind.introspect.AnnotatedMethod
import com.fasterxml.jackson.databind.introspect.AnnotatedParameter
import com.fasterxml.jackson.databind.introspect.NopAnnotationIntrospector
import java.lang.reflect.Constructor
import kotlin.reflect.jvm.kotlinFunction

/**
 * Reads requests and writes every reply; tests use it to pin the reply shapes the app reads.
 *
 * Not `jacksonObjectMapper()`: that one reads the Kotlin declaration of every class it writes, for
 * which it loads Kotlin's reflection (some 1,500 classes, 25 MB and a third of a second in every
 * plugin's process). Only the names of the properties come from there, and those [KotlinPropertyNames]
 * finds by itself.
 */
internal val replyMapper: ObjectMapper by lazy {
    val mapper = ObjectMapper()
    val names = AnnotationIntrospector.pair(mapper.serializationConfig.annotationIntrospector, KotlinPropertyNames)
    mapper.setAnnotationIntrospector(names)
}

/**
 * The names jackson-module-kotlin gives properties where they differ from those of a Java bean.
 * `ReplyMapperTest` compares them for every class of the library and of this program.
 */
internal object KotlinPropertyNames : NopAnnotationIntrospector() {
    private fun readResolve(): Any = KotlinPropertyNames

    override fun findImplicitPropertyName(member: AnnotatedMember): String? = when {
        member.declaringClass.getAnnotation(Metadata::class.java) == null -> null
        member is AnnotatedMethod && member.parameterCount == 0 -> nameOfGetter(member.name)
        member is AnnotatedParameter && member.hasAnnotation(JsonProperty::class.java) -> nameOfParameter(member)
        else -> null
    }

    /** `isNew()` is the property `isNew`, not `new`; a getter of a value class ends in `-` and a hash. */
    private fun nameOfGetter(name: String): String? = when {
        name.startsWith("is") -> name.substringBefore('-')
        name.startsWith("get") && '-' in name -> name.removePrefix("get").substringBefore('-').replaceFirstChar(Char::lowercase)
        else -> null
    }

    /**
     * `@JsonProperty` before a property in a constructor belongs to the parameter, whose name only
     * Kotlin knows. The few classes with one cost its reflection when the first of them is written.
     */
    private fun nameOfParameter(parameter: AnnotatedParameter): String? {
        val constructor = parameter.owner.annotated as? Constructor<*> ?: return null
        return constructor.kotlinFunction?.parameters?.getOrNull(parameter.index)?.name
    }
}
