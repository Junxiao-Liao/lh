#include <stddef.h>
#include <stdint.h>

#define SMALLEST_SIZE_FOR_STRING_INSTRUCTION 1024

#define LOAD(type, from) \
    ({ type loaded; __builtin_memcpy(&loaded, (from), sizeof loaded); loaded; })
#define STORE(to, value) __builtin_memcpy((to), &(value), sizeof(value))

typedef long long sixteen_bytes __attribute__((vector_size(16)));

#define MOVE_BOTH_ENDS(type)                          \
    do {                                              \
        type first = LOAD(type, source);              \
        type last = LOAD(type, source + size - sizeof(type)); \
        STORE(target, first);                         \
        STORE(target + size - sizeof(type), last);    \
    } while (0)

static inline __attribute__((always_inline)) void move_small(
    char *target, const char *source, size_t size)
{
    if (size >= 16)
        MOVE_BOTH_ENDS(sixteen_bytes);
    else if (size >= 8)
        MOVE_BOTH_ENDS(uint64_t);
    else if (size >= 4)
        MOVE_BOTH_ENDS(uint32_t);
    else if (size >= 2)
        MOVE_BOTH_ENDS(uint16_t);
    else if (size == 1)
        *target = *source;
}

static inline __attribute__((always_inline)) void move_32_bytes(
    char *target, const char *source)
{
    sixteen_bytes first = LOAD(sixteen_bytes, source);
    sixteen_bytes second = LOAD(sixteen_bytes, source + 16);
    STORE(target, first);
    STORE(target + 16, second);
}

static inline __attribute__((always_inline)) void move_from_start(
    char *target, const char *source, size_t size)
{
    sixteen_bytes last[2] = {
        LOAD(sixteen_bytes, source + size - 32),
        LOAD(sixteen_bytes, source + size - 16),
    };
    if (size >= SMALLEST_SIZE_FOR_STRING_INSTRUCTION) {
        char *next_target = target;
        size_t words = size / 8;
        __asm__ volatile("rep movsq"
                         : "+D"(next_target), "+S"(source), "+c"(words)
                         :
                         : "memory");
    } else {
        for (size_t done = 0; done + 32 < size; done += 32)
            move_32_bytes(target + done, source + done);
    }
    STORE(target + size - 32, last[0]);
    STORE(target + size - 16, last[1]);
}

static inline __attribute__((always_inline)) void move_from_end(
    char *target, const char *source, size_t size)
{
    sixteen_bytes first[2] = {
        LOAD(sixteen_bytes, source),
        LOAD(sixteen_bytes, source + 16),
    };
    for (size_t left = size; left > 32; left -= 32)
        move_32_bytes(target + left - 32, source + left - 32);
    STORE(target, first[0]);
    STORE(target + 16, first[1]);
}

void *memcpy(void *restrict target, const void *restrict source, size_t size)
{
    if (size <= 32)
        move_small(target, source, size);
    else
        move_from_start(target, source, size);
    return target;
}

void *memmove(void *target, const void *source, size_t size)
{
    if (size <= 32)
        move_small(target, source, size);
    else if ((uintptr_t)target - (uintptr_t)source >= size)
        move_from_start(target, source, size);
    else
        move_from_end(target, source, size);
    return target;
}
