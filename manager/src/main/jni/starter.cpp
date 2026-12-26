extern "C" int shizuku_starter_main(int argc, char **argv, int debuggable);

int main(int argc, char *argv[]) {
#ifdef DEBUG
    return shizuku_starter_main(argc, argv, 1);
#else
    return shizuku_starter_main(argc, argv, 0);
#endif
}
