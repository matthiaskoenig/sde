#include <stdlib.h>
#include <math.h>
#include <kinsol/kinsol.h>
#include <nvector/nvector_serial.h>
#include <sunlinsol/sunlinsol_dense.h>

typedef int (*evaluate_fn)(void *, const double *, double *, int);
typedef struct {
    SUNContext context;
    void *kin;
    SUNMatrix matrix;
    SUNLinearSolver linear;
    N_Vector x, scale;
    double *row_major;
    evaluate_fn evaluate;
    void *data;
} workspace;

static int residual(N_Vector x, N_Vector r, void *data) {
    workspace *w = data;
    return w->evaluate(w->data, NV_DATA_S(x), NV_DATA_S(r), 0);
}

static int jacobian(N_Vector x, N_Vector r, SUNMatrix j, void *data,
                    N_Vector tmp1, N_Vector tmp2) {
    workspace *w = data;
    int status = w->evaluate(w->data, NV_DATA_S(x), w->row_major, 1);
    if (status != 0) return status;
    int n = NV_LENGTH_S(x);
    for (int i = 0; i < n; ++i)
        for (int k = 0; k < n; ++k)
            SM_ELEMENT_D(j, i, k) = w->row_major[i*n+k];
    return 0;
}

void sde_kin_free(workspace *w) {
    if (!w) return;
    if (w->kin) KINFree(&w->kin);
    if (w->linear) SUNLinSolFree(w->linear);
    if (w->matrix) SUNMatDestroy(w->matrix);
    if (w->x) N_VDestroy(w->x);
    if (w->scale) N_VDestroy(w->scale);
    if (w->context) SUNContext_Free(&w->context);
    free(w->row_major);
    free(w);
}

workspace *sde_kin_new(int n) {
    workspace *w = calloc(1, sizeof(*w));
    if (!w) return NULL;
    if (SUNContext_Create(SUN_COMM_NULL, &w->context) ||
        SUNContext_ClearErrHandlers(w->context)) goto fail;
    w->x = N_VNew_Serial(n, w->context);
    w->scale = N_VNew_Serial(n, w->context);
    w->matrix = SUNDenseMatrix(n, n, w->context);
    w->row_major = malloc(sizeof(double)*n*n);
    if (!w->x || !w->scale || !w->matrix || !w->row_major) goto fail;
    w->linear = SUNLinSol_Dense(w->x, w->matrix, w->context);
    w->kin = KINCreate(w->context);
    if (!w->linear || !w->kin ||
        KINInit(w->kin, residual, w->x) ||
        KINSetUserData(w->kin, w) ||
        KINSetLinearSolver(w->kin, w->linear, w->matrix) ||
        KINSetJacFn(w->kin, jacobian) ||
        KINSetFuncNormTol(w->kin, 1e-10) ||
        KINSetScaledStepTol(w->kin, 1e-14) ||
        KINSetMaxSetupCalls(w->kin, 1) ||
        KINSetNumMaxIters(w->kin, 32)) goto fail;
    return w;
fail:
    sde_kin_free(w);
    return NULL;
}

int sde_kin_solve(workspace *w, double *z, evaluate_fn evaluate, void *data) {
    int n = NV_LENGTH_S(w->x);
    for (int i = 0; i < n; ++i) {
        NV_Ith_S(w->x, i) = z[i];
        NV_Ith_S(w->scale, i) = 1.0 / fmax(1.0, fabs(z[i]));
    }
    w->evaluate = evaluate;
    w->data = data;
    int status = KINSol(w->kin, w->x, KIN_LINESEARCH, w->scale, w->scale);
    w->data = NULL;
    w->evaluate = NULL;
    if (status != KIN_SUCCESS && status != KIN_INITIAL_GUESS_OK) return status;
    for (int i = 0; i < n; ++i) z[i] = NV_Ith_S(w->x, i);
    return 0;
}
