#include <cuda_runtime.h>
#include <stdio.h>
#include <stdint.h>

__global__ void set_cond(cudaGraphConditionalHandle h, unsigned int v) {
    cudaGraphSetConditional(h, v);
}
__global__ void add_val(int *out, int delta) {
    *out += delta;
}
__global__ void loop_step(cudaGraphConditionalHandle h, int *cnt, int limit) {
    int c = (*cnt) + 1;
    *cnt = c;
    cudaGraphSetConditional(h, c < limit ? 1U : 0U);
}

static int check(cudaError_t e, const char *s) {
    if (e != cudaSuccess) { printf("FAIL %s: %d (%s)\n", s, (int)e, cudaGetErrorString(e)); return 1; }
    return 0;
}

int main(void) {
    int *d_out = NULL;
    if (check(cudaMalloc(&d_out, 16), "cudaMalloc")) return 1;
    cudaStream_t st = NULL;
    if (check(cudaStreamCreate(&st), "streamCreate")) return 1;

    /* Test 1: IF / ELSE */
    for (unsigned int cond = 0; cond <= 1; cond++) {
        cudaMemset(d_out, 0, 16);
        cudaGraph_t g = NULL;
        if (check(cudaGraphCreate(&g, 0), "if_create")) return 1;
        cudaGraphConditionalHandle h = 0;
        if (check(cudaGraphConditionalHandleCreate(&h, g, 0, cudaGraphCondAssignDefault), "if_h")) return 1;
        cudaGraphNode_t n0 = NULL, n1 = NULL;
        void *a0[] = { &h, &cond };
        cudaKernelNodeParams k0 = {0};
        k0.func = (void *)set_cond; k0.gridDim = dim3(1); k0.blockDim = dim3(1); k0.kernelParams = a0;
        if (check(cudaGraphAddKernelNode(&n0, g, NULL, 0, &k0), "if_k0")) return 1;

        cudaGraphNodeParams np = {};
        np.type = cudaGraphNodeTypeConditional;
        np.conditional.handle = h;
        np.conditional.type = cudaGraphCondTypeIf;
        np.conditional.size = 2;
        if (check(cudaGraphAddNode(&n1, g, &n0, NULL, 1, &np), "if_add")) return 1;

        int v_then = 100, v_else = 200;
        void *at[] = { &d_out, &v_then };
        void *ae[] = { &d_out, &v_else };
        cudaKernelNodeParams kt = {0}, ke = {0};
        kt.func = (void *)add_val; kt.gridDim = dim3(1); kt.blockDim = dim3(1); kt.kernelParams = at;
        ke.func = (void *)add_val; ke.gridDim = dim3(1); ke.blockDim = dim3(1); ke.kernelParams = ae;
        cudaGraphNode_t nt = NULL, ne = NULL;
        if (check(cudaGraphAddKernelNode(&nt, np.conditional.phGraph_out[0], NULL, 0, &kt), "if_then")) return 1;
        if (check(cudaGraphAddKernelNode(&ne, np.conditional.phGraph_out[1], NULL, 0, &ke), "if_else")) return 1;

        cudaGraphExec_t ex = NULL;
        if (check(cudaGraphInstantiate(&ex, g, 0), "if_inst")) return 1;
        if (check(cudaGraphLaunch(ex, st), "if_launch")) return 1;
        if (check(cudaStreamSynchronize(st), "if_sync")) return 1;
        int got = 0; cudaMemcpy(&got, d_out, 4, cudaMemcpyDeviceToHost);
        int exp = cond ? 100 : 200;
        printf("COND_IF cond=%u got=%d exp=%d %s\n", cond, got, exp, got == exp ? "PASS" : "FAIL");
        cudaGraphExecDestroy(ex); cudaGraphDestroy(g);
        if (got != exp) return 2;
    }

    /* Test 2: WHILE loop (5 iterations) */
    {
        cudaMemset(d_out, 0, 16);
        cudaGraph_t g = NULL;
        if (check(cudaGraphCreate(&g, 0), "w_create")) return 1;
        cudaGraphConditionalHandle h = 0;
        if (check(cudaGraphConditionalHandleCreate(&h, g, 1, cudaGraphCondAssignDefault), "w_h")) return 1;
        cudaGraphNodeParams np = {};
        np.type = cudaGraphNodeTypeConditional;
        np.conditional.handle = h;
        np.conditional.type = cudaGraphCondTypeWhile;
        np.conditional.size = 1;
        cudaGraphNode_t nw = NULL, nb = NULL;
        if (check(cudaGraphAddNode(&nw, g, NULL, NULL, 0, &np), "w_add")) return 1;
        int lim = 5;
        void *aw[] = { &h, &d_out, &lim };
        cudaKernelNodeParams kw = {0};
        kw.func = (void *)loop_step; kw.gridDim = dim3(1); kw.blockDim = dim3(1); kw.kernelParams = aw;
        if (check(cudaGraphAddKernelNode(&nb, np.conditional.phGraph_out[0], NULL, 0, &kw), "w_body")) return 1;
        cudaGraphExec_t ex = NULL;
        if (check(cudaGraphInstantiate(&ex, g, 0), "w_inst")) return 1;
        /* Launch twice to verify defaultLaunchValue resets on each launch! */
        for (int run = 0; run < 2; run++) {
            cudaMemset(d_out, 0, 16);
            if (check(cudaGraphLaunch(ex, st), "w_launch")) return 1;
            if (check(cudaStreamSynchronize(st), "w_sync")) return 1;
            int got = 0; cudaMemcpy(&got, d_out, 4, cudaMemcpyDeviceToHost);
            printf("COND_WHILE run=%d got=%d exp=5 %s\n", run, got, got == 5 ? "PASS" : "FAIL");
            if (got != 5) return 3;
        }
        cudaGraphExecDestroy(ex); cudaGraphDestroy(g);
    }

    /* Test 3: SWITCH (case 2 of 3) */
    {
        cudaMemset(d_out, 0, 16);
        cudaGraph_t g = NULL;
        if (check(cudaGraphCreate(&g, 0), "s_create")) return 1;
        cudaGraphConditionalHandle h = 0;
        if (check(cudaGraphConditionalHandleCreate(&h, g, 0, cudaGraphCondAssignDefault), "s_h")) return 1;
        unsigned int sel = 2;
        void *a0[] = { &h, &sel };
        cudaKernelNodeParams k0 = {0};
        k0.func = (void *)set_cond; k0.gridDim = dim3(1); k0.blockDim = dim3(1); k0.kernelParams = a0;
        cudaGraphNode_t n0 = NULL, ns = NULL;
        if (check(cudaGraphAddKernelNode(&n0, g, NULL, 0, &k0), "s_k0")) return 1;
        cudaGraphNodeParams np = {};
        np.type = cudaGraphNodeTypeConditional;
        np.conditional.handle = h;
        np.conditional.type = cudaGraphCondTypeSwitch;
        np.conditional.size = 3;
        if (check(cudaGraphAddNode(&ns, g, &n0, NULL, 1, &np), "s_add")) return 1;
        int vals[3] = { 11, 22, 33 };
        for (int i = 0; i < 3; i++) {
            void *ai[] = { &d_out, &vals[i] };
            cudaKernelNodeParams ki = {0};
            ki.func = (void *)add_val; ki.gridDim = dim3(1); ki.blockDim = dim3(1); ki.kernelParams = ai;
            cudaGraphNode_t ni = NULL;
            if (check(cudaGraphAddKernelNode(&ni, np.conditional.phGraph_out[i], NULL, 0, &ki), "s_body")) return 1;
        }
        cudaGraphExec_t ex = NULL;
        if (check(cudaGraphInstantiate(&ex, g, 0), "s_inst")) return 1;
        if (check(cudaGraphLaunch(ex, st), "s_launch")) return 1;
        if (check(cudaStreamSynchronize(st), "s_sync")) return 1;
        int got = 0; cudaMemcpy(&got, d_out, 4, cudaMemcpyDeviceToHost);
        printf("COND_SWITCH sel=2 got=%d exp=33 %s\n", got, got == 33 ? "PASS" : "FAIL");
        cudaGraphExecDestroy(ex); cudaGraphDestroy(g);
        if (got != 33) return 4;
    }

    cudaStreamDestroy(st); cudaFree(d_out);
    printf("COND_GRAPH_ALL_PASS\n");
    return 0;
}
