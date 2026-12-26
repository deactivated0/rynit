#define _GNU_SOURCE
#include <stdbool.h>
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static atomic_bool running = true;
static atomic_bool started = false;
static atomic_uint_fast64_t sinks[64];

struct worker_arg {
    unsigned id;
};

static uint64_t now_ns(void) {
    struct timespec value;
    if (clock_gettime(CLOCK_MONOTONIC_RAW, &value) != 0) {
        perror("clock_gettime");
        exit(2);
    }
    return (uint64_t)value.tv_sec * 1000000000ULL + (uint64_t)value.tv_nsec;
}

static void *worker(void *opaque) {
    const struct worker_arg *arg = opaque;
    uint64_t state = 0x9e3779b97f4a7c15ULL ^ arg->id;
    while (atomic_load_explicit(&running, memory_order_relaxed)
           && !atomic_load_explicit(&started, memory_order_acquire)) {
        sched_yield();
    }
    while (atomic_load_explicit(&running, memory_order_relaxed)) {
        for (unsigned i = 0; i < 32768; ++i) {
            state = state * 6364136223846793005ULL + i + 1442695040888963407ULL;
        }
        atomic_store_explicit(&sinks[arg->id], state, memory_order_relaxed);
    }
    return NULL;
}

static int compare_u64(const void *left, const void *right) {
    const uint64_t a = *(const uint64_t *)left;
    const uint64_t b = *(const uint64_t *)right;
    return (a > b) - (a < b);
}

static uint64_t percentile(const uint64_t *sorted, size_t count, unsigned percent) {
    const size_t rank = ((size_t)percent * count + 99) / 100;
    return sorted[rank == 0 ? 0 : rank - 1];
}

static unsigned parse_positive(const char *value, unsigned max, const char *name) {
    char *end = NULL;
    errno = 0;
    const unsigned long parsed = strtoul(value, &end, 10);
    if (errno || !end || *end || parsed == 0 || parsed > max) {
        fprintf(stderr, "invalid %s: %s\n", name, value);
        exit(2);
    }
    return (unsigned)parsed;
}

int main(int argc, char **argv) {
    if (argc != 4) {
        fprintf(stderr, "usage: %s FRAMES WORKERS ITERATIONS_PER_FRAME\n", argv[0]);
        return 2;
    }
    const unsigned frames = parse_positive(argv[1], 100000, "frame count");
    const unsigned workers = parse_positive(argv[2], 63, "worker count");
    const unsigned iterations = parse_positive(argv[3], 100000000, "frame iterations");
    uint64_t *samples = calloc(frames, sizeof(*samples));
    pthread_t *threads = calloc(workers, sizeof(*threads));
    struct worker_arg *args = calloc(workers, sizeof(*args));
    if (!samples || !threads || !args) {
        perror("calloc");
        return 2;
    }
    for (unsigned i = 0; i < workers; ++i) {
        args[i].id = i;
        const int error = pthread_create(&threads[i], NULL, worker, &args[i]);
        if (error != 0) {
            errno = error;
            perror("pthread_create");
            atomic_store(&running, false);
            for (unsigned j = 0; j < i; ++j) {
                pthread_join(threads[j], NULL);
            }
            return 2;
        }
    }
    atomic_store_explicit(&started, true, memory_order_release);
    uint64_t checksum = 0;
    for (unsigned frame = 0; frame < frames; ++frame) {
        uint64_t state = 0x243f6a8885a308d3ULL ^ frame;
        const uint64_t start = now_ns();
        for (unsigned i = 0; i < iterations; ++i) {
            state = state * 2862933555777941757ULL + 3037000493ULL + i;
        }
        const uint64_t end = now_ns();
        samples[frame] = end - start;
        checksum ^= state;
    }
    atomic_store_explicit(&running, false, memory_order_relaxed);
    for (unsigned i = 0; i < workers; ++i) {
        void *result = NULL;
        const int error = pthread_join(threads[i], &result);
        if (error != 0 || result != NULL) {
            fprintf(stderr, "worker %u failed\n", i);
            return 2;
        }
    }
    qsort(samples, frames, sizeof(*samples), compare_u64);
    __uint128_t sum = 0;
    for (unsigned i = 0; i < frames; ++i) {
        sum += samples[i];
    }
    printf("{\"frames\":%u,\"workers\":%u,\"iterations_per_frame\":%u,"
           "\"mean_ns\":%llu,\"p50_ns\":%llu,\"p95_ns\":%llu,\"p99_ns\":%llu,"
           "\"max_ns\":%llu,\"checksum\":%llu,\"frame_ns_sorted\":[",
           frames, workers, iterations,
           (unsigned long long)(sum / frames),
           (unsigned long long)percentile(samples, frames, 50),
           (unsigned long long)percentile(samples, frames, 95),
           (unsigned long long)percentile(samples, frames, 99),
           (unsigned long long)samples[frames - 1],
           (unsigned long long)checksum);
    for (unsigned i = 0; i < frames; ++i) {
        printf("%s%llu", i ? "," : "", (unsigned long long)samples[i]);
    }
    puts("]}");
    free(args);
    free(threads);
    free(samples);
    return 0;
}
