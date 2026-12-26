#include <cstdint>
#include <cstddef>
#include <sys/types.h>
#include "misc.h"

extern "C" {
int shizuku_copyfile(const char *, const char *);
uintptr_t shizuku_memsearch(uintptr_t, uintptr_t, const void *, size_t);
int shizuku_switch_mnt_ns(int);
int shizuku_get_proc_name(int, char *, size_t);
void shizuku_foreach_proc(void (*)(pid_t));
char *shizuku_trim(char *);
}

static foreach_proc_function *current_proc_callback = nullptr;

extern "C" void shizuku_foreach_proc_trampoline(pid_t pid) {
    if (current_proc_callback != nullptr) {
        current_proc_callback(pid);
    }
}

int copyfile(const char *src_path, const char *dst_path) {
    return shizuku_copyfile(src_path, dst_path);
}

uintptr_t memsearch(uintptr_t start, uintptr_t end, const void *value, size_t size) {
    return shizuku_memsearch(start, end, value, size);
}

int switch_mnt_ns(int pid) {
    return shizuku_switch_mnt_ns(pid);
}

int get_proc_name(int pid, char *name, size_t size) {
    return shizuku_get_proc_name(pid, name, size);
}

void foreach_proc(foreach_proc_function *func) {
    current_proc_callback = func;
    shizuku_foreach_proc(shizuku_foreach_proc_trampoline);
    current_proc_callback = nullptr;
}

char *trim(char *str) {
    return shizuku_trim(str);
}
