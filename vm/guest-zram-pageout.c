#include <stdio.h>
#include <sys/mman.h>
#include <string.h>

int main(int argc, char **argv)
{
    const char *label = "ZRAM";
    if (argc == 2 && strcmp(argv[1], "SWAPFILE") == 0)
        label = "SWAPFILE";
    else if (argc > 1 && strcmp(argv[1], "ZRAM") != 0) {
        fputs("expected optional pageout label ZRAM or SWAPFILE\n", stderr);
        return 2;
    }

    const size_t size = 16 * 1024 * 1024;
    volatile unsigned char *memory = mmap(NULL, size, PROT_READ | PROT_WRITE,
                                          MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (memory == MAP_FAILED) {
        perror("mmap");
        return 1;
    }
    for (size_t i = 0; i < size; ++i)
        memory[i] = (unsigned char)(i % 251);
    if (madvise((void *)memory, size, MADV_PAGEOUT) != 0) {
        perror("madvise");
        return 1;
    }

    FILE *stats = fopen("/proc/self/smaps_rollup", "r");
    if (!stats) {
        perror("smaps_rollup");
        return 1;
    }
    char line[256];
    unsigned long swap_kib = 0;
    while (fgets(line, sizeof(line), stats) && sscanf(line, "Swap: %lu kB", &swap_kib) != 1)
        ;
    fclose(stats);
    if (swap_kib == 0) {
        fputs("kernel did not swap any probe pages\n", stderr);
        return 1;
    }
    for (size_t i = 0; i < size; ++i) {
        if (memory[i] != (unsigned char)(i % 251)) {
            fputs("page contents changed after page-in\n", stderr);
            return 1;
        }
    }
    printf("RYNIT_%s_PAGEOUT swapped_kib=%lu verified_bytes=%zu\n", label, swap_kib, size);
    return munmap((void *)memory, size) != 0;
}
