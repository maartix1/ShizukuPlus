#include "cgroup.h"

extern "C" bool shizuku_cgroup_switch(const char *, int);

namespace cgroup {
bool switch_cgroup(const char *path, int pid) {
    return shizuku_cgroup_switch(path, pid);
}
}
