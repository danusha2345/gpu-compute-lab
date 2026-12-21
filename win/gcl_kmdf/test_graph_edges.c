/* Compile and link against the local nvcuda.lib.
 * Run next to GCL6 nvcuda.dll. Does not require cuInit or a physical GPU. */
#include <stddef.h>
typedef void *CUgraph, *CUgraphNode;
typedef int CUresult;
typedef struct { unsigned char bytes[8]; } CUgraphEdgeData;
#define CUDA_ERROR_INVALID_VALUE 1
#define CUDA_ERROR_NOT_SUPPORTED 801
#include <stdio.h>
#include <assert.h>
CUresult cuGraphCreate(CUgraph *phGraph, unsigned int flags);
CUresult cuGraphDestroy(CUgraph hGraph);
CUresult cuGraphAddEmptyNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps);
CUresult cuGraphAddDependencies_v2(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, const void *edgeData, size_t numDependencies);
CUresult cuGraphRemoveDependencies_v2(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, const void *edgeData, size_t numDependencies);
CUresult cuGraphGetEdges_v2(CUgraph hGraph, CUgraphNode *from, CUgraphNode *to, void *edgeData, size_t *numEdges);
CUresult cuGraphGetRootNodes(CUgraph hGraph, CUgraphNode *rootNodes, size_t *numRootNodes);
CUresult cuGraphNodeGetDependencies_v2(CUgraphNode hNode, CUgraphNode *dependencies, void *edgeData, size_t *numDependencies);
CUresult cuGraphNodeGetDependentNodes_v2(CUgraphNode hNode, CUgraphNode *dependentNodes, void *edgeData, size_t *numDependentNodes);
CUresult cuGraphClone(CUgraph *phGraphClone, CUgraph originalGraph);
int main(void) {
    CUgraph g, clone;
    CUgraphNode v[5]={0}, out[5]={0}, to[5]={0};
    assert(!cuGraphCreate(&g,0));
    for(int i=0;i<3;i++) assert(!cuGraphAddEmptyNode(v+i,g,NULL,0));
    assert(!cuGraphAddEmptyNode(v+3,g,v,2));
    assert(!cuGraphAddEmptyNode(v+4,g,v+3,1));
    size_t n=5; assert(!cuGraphGetRootNodes(g,out,&n) && n==3 && out[2]==v[2]);
    n=5; assert(!cuGraphGetEdges_v2(g,out,to,NULL,&n) && n==3 && out[2]==v[3] && to[2]==v[4]);
    assert(cuGraphAddDependencies_v2(g,v+2,v+3,NULL,2)==CUDA_ERROR_INVALID_VALUE);
    assert(cuGraphAddDependencies_v2(g,v+3,v,NULL,1)==CUDA_ERROR_NOT_SUPPORTED);
    assert(!cuGraphAddDependencies_v2(g,v+2,v+3,NULL,1));
    n=0;assert(!cuGraphNodeGetDependencies_v2(v[3],NULL,NULL,&n) && n==3);
    n=2;assert(!cuGraphNodeGetDependentNodes_v2(v[2],out,NULL,&n) && n==1 && out[0]==v[3] && !out[1]);
    assert(!cuGraphClone(&clone,g));
    CUgraphEdgeData data={0}; ((unsigned char*)&data)[0]=1;
    assert(cuGraphRemoveDependencies_v2(g,v+2,v+3,&data,1)==CUDA_ERROR_NOT_SUPPORTED);
    assert(!cuGraphRemoveDependencies_v2(g,v+2,v+3,NULL,1));
    assert(cuGraphRemoveDependencies_v2(g,v+2,v+3,NULL,1)==CUDA_ERROR_INVALID_VALUE);
    n=1; assert(!cuGraphGetEdges_v2(g,out,to,&data,&n) && n==1 && !((unsigned char*)&data)[0]);
    assert(!cuGraphDestroy(g));
    n=0; assert(!cuGraphGetEdges_v2(clone,NULL,NULL,NULL,&n) && n==4);
    assert(!cuGraphDestroy(clone));
    puts("GCL_GRAPH_EDGES_PASS");
    return 0;
}

