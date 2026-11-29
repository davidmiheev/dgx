// Baseline: DGraphX's tinyexpr on the same workloads as src/main.rs.
//
//   cc -O2 -o tinyexpr_bench tinyexpr_bench.c <DGraphX>/tinyexpr.c -I<DGraphX> -lm
//   ./tinyexpr_bench

#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include "tinyexpr.h"

#define SIDE 576
#define RUNS 9

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec*1e-9;
}

static int cmp(const void *a, const void *b) {
    double d = *(const double*)a - *(const double*)b;
    return (d > 0) - (d < 0);
}

static void bench(const char *name, const char *src, const char *v0, const char *v1,
                  double lo, double hi, int two) {
    double a = 0, b = 0, t[RUNS + 2];
    te_variable vars[] = {{v0, &a, 0, 0}, {v1, &b, 0, 0}};
    int err;
    te_expr *e = te_compile(src, vars, two ? 2 : 1, &err);
    if (!e) { printf("%s: error at %d\n", name, err); return; }
    double step = (hi - lo)/(SIDE - 1);
    volatile double sink;
    for (int r = 0; r < RUNS + 2; r++) {
        double s = 0, start = now();
        for (int k = 0; k < SIDE*SIDE; k++) {
            if (two) { a = lo + (k % SIDE)*step; b = lo + (k / SIDE)*step; }
            else a = lo + k*(hi - lo)/(SIDE*SIDE - 1);
            s += te_eval(e);
        }
        sink = s;
        t[r] = now() - start;
    }
    (void)sink;
    qsort(t + 2, RUNS, sizeof *t, cmp);
    double med = t[2 + RUNS/2];
    printf("| C tinyexpr | %s | %.1f | %.2f |\n", name, med*1e9/(SIDE*SIDE), med*1e3);
    te_free(e);
}

int main(void) {
    printf("| Engine | Workload | ns/eval | ms/pass |\n|---|---|---:|---:|\n");
    bench("u", "3*cos(3*sqrt(x*x+y*y))*exp(-sqrt(x*x+y*y)/3.)", "x", "y", -5, 5, 1);
    bench("px", "3*(3+cos(t/2.)*sin(s) - sin(t/2.)*sin(2*s))*cos(t)", "t", "s", -3.14159265358979, 3.14159265358979, 1);
    bench("f", "10./x/x-9./x", "x", "y", -5, 5, 0);
    return 0;
}
