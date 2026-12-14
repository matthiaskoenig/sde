# SBML SDE draft specification suggestions

These are proposed edits for discussion. MUST and SHOULD describe proposed requirements for a first release. They have no standing as an approved SBML package.

Each numbered item starts with a placement note linked to the live draft. The following paragraph contains the proposal.

[Open the plain-text version for Google Docs](specification-suggestions.txt)

## Proposed requirements

### 1. Give each Wiener process an identity

Find [Proposal](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.t7acf2sutu02). Insert after the opening sentence introducing KineticLaw and RateRule. In [RateRule Extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.p2wexu9hv3px), revise the paragraph after Figure 2 to allow explicit sharing.

A kineticLaw or rateRule MAY contain several diffusionTerm elements. Each term MUST either reference a Wiener process declared by the model or introduce its own independent process by omitting the reference. Reusing a reference means using the same increment over the same interval, including across reactions and rate rules. Distinct processes are independent. Identical MathML expressions alone never imply sharing. Reject duplicate process identifiers and unresolved references.

### 2. Define how reactions and rules form the diffusion matrix

Find [KineticLaw extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.x11766oowykk). Replace the mass balance paragraph after the MathML restrictions and the final paragraph immediately before [RateRule Extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.p2wexu9hv3px). Retain the intervening discussion of Core math for proposal 5.

For n state variables and m Wiener processes, write dX = f dt + G dW, where G has n rows and m columns. Add contributions to the same entry before computing covariance. Each reaction MUST apply one stochastic extent increment to all affected species using signed stoichiometry and applicable Core conversion factors, just as for drift. For A → B with unit factors, a single amplitude g contributes the column (−g, +g)ᵀ. A + B is then conserved on every path. Two rate rules achieve the same result only if their increments cancel path by path.

### 3. Define diffusion coefficients and units

Find [KineticLaw extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.x11766oowykk). Add after the first paragraph defining the two MathML children. List DriftTerm before DiffusionTerm so the terms match their descriptions.

A diffusionTerm MUST give a signed amplitude. For a time interval h, a standard Wiener increment has mean zero and variance h. A rate rule for X therefore uses units X/time for drift and X/√time for diffusion. A kinetic law uses extent/time and extent/√time. With independent channels, instantaneous state covariance per unit time is GGᵀ. For example, an amplitude of 3 gives a variance rate of 9. Authors should supply the amplitude directly, without a random draw or a step-size factor.

### 4. Specify the integral independently of the solver

Find [Validation Rules](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.pzibu8c1t65g). Replace R1. Align the two bullets in [Integral types](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.u0ak74s2z4ab) and the integral attribute paragraph above Figure 1 in [KineticLaw extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.x11766oowykk).

Replace R1 with a model-level integral convention, defaulting to Itô. An explicit kineticLaw or rateRule setting overrides the default for its diffusion terms. The first release SHOULD permit Itô and Stratonovich and require a single effective convention across all diffusion terms. Reject mixed effective conventions under this profile. A simulator MUST preserve the interpretation or report it as unsupported. For example, dX = bX ∘ dW in Stratonovich form has Itô drift b²X/2 for constant b. Choosing a time-stepping algorithm alone does not specify the model.

### 5. Resolve missing terms and the meaning of Core math

Find [KineticLaw extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.x11766oowykk). Replace the three paragraphs between the opening definition and the integral attribute paragraph. Update the best practice paragraph below Figure 1 and the second question in [Open Questions](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.25ez8xnkzqb0) accordingly.

In SDE mode, a kineticLaw or rateRule with any SDE term MUST use only its SDE terms. An absent drift is zero and absent diffusion contributes no noise. With no SDE terms, use Core math as deterministic drift. If neither source specifies a needed rate, report it as undefined. Core math supplied alongside SDE terms describes a separate deterministic projection. Remove the requirement that it reproduce the ensemble mean. Even for Itô drift f(X) = X², E[X²] differs from E[X]² whenever X has positive variance.

### 6. Declare the mathematical effect of the package

Find [Proposal](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.t7acf2sutu02). Add the package declaration requirement before [KineticLaw extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.x11766oowykk). Remove the claim in its second paragraph that unsupported tools may ignore the package.

Every document declaring the SDE package MUST set sde:required="true" on the sbml root because SDE terms can change Core dynamics. A simulator without SDE support MUST report that limitation. It may run a clearly labeled Core projection only on explicit request and only when fully specified. Core assigns the required flag per package, independent of the constructs used in a particular file. See [SBML Level 3 Version 2 Core, Release 2, section 4.1.3](https://sbml.org/specifications/sbml-level-3/version-2/core/release-2/sbml-level-3-version-2-release-2-core.pdf#page=35).

### 7. Preserve the units and meaning of species symbols

Find [KineticLaw extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.x11766oowykk). Add after the reaction update rule in proposal 2, before [RateRule Extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.p2wexu9hv3px). Apply the conversion to the compartment factors in [Example: Kinetic Law Extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.ce7ex7fx76ie).

Interpret species identifiers according to Core, including hasOnlySubstanceUnits and compartment dimensions. For a fixed positive volume V and amount N = VC, converting a concentration rate rule to amounts MUST multiply both drift and diffusion by V. Conversely, divide reaction-derived amount increments by the receiving species’ own volume to obtain concentration increments. A first release limited to fixed volumes MUST reject changing volumes. Future support for stochastic volumes needs an explicit change of variables, including the Itô cross-variation term in d(VC) = V dC + C dV + d[V,C].

### 8. Keep Core ownership rules for state updates

Find [RateRule Extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.p2wexu9hv3px). Insert after the opening paragraph that extends rate rules, before Figure 2. Add the corresponding target checks after R2 in [Validation Rules](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.pzibu8c1t65g).

Reaction drift and diffusion MUST exclude boundary species from updates. Boundary species may still appear in formulas and a nonconstant boundary species may be a rate-rule target. Reject rules targeting constants, conflicting rules for the same variable, and a rate rule targeting a nonboundary species that participates as a reactant or product. Apply these checks even if a coefficient happens to evaluate to zero.

### 9. Keep random sampling out of coefficient evaluation

Find [Validation Rules](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.pzibu8c1t65g). Replace R2 and update the paragraph on MathML restrictions immediately below Figure 1 in [KineticLaw extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.x11766oowykk).

Refine R2 to prohibit draws from distributions in either coefficient, including through called functions. Given the same time, state and parameter values, repeated evaluations MUST return the same coefficients. A separately specified draw at initialization may supply a parameter that remains fixed during a trajectory. This distinction allows uncertainty in initial conditions without drawing again at each solver stage. See the [SBML Level 3 Distributions specification](https://sbml.org/documents/specifications/level-3/version-1/distrib/).

### 10. Specify how tools handle unsupported constructs

Find [Validation Rules](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.pzibu8c1t65g). Insert after R2 and any new target checks, before [Open Questions](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.25ez8xnkzqb0). Distinguish tool capabilities from model validity.

Publish a capability table for validation, import and simulation. Until their interaction with SDEs is defined, simulators implementing the basic profile MUST identify and decline unsupported events, delays, algebraic constraints and rateOf expressions involving stochastic states. A Wiener-driven path generally has no ordinary time derivative. Distinguish invalid models from valid models outside a tool’s capabilities. Diagnostics should identify the construct and its location.

### 11. Keep simulation settings separate from model equations

Find [Integral types](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.u0ak74s2z4ab). Add after the second bullet recommending the two most common integrals, immediately before [Validation Rules](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.pzibu8c1t65g).

The model MUST specify the process, coefficient formulas, channel sharing and integral convention. A reproducible experiment SHOULD record the algorithm, step size or tolerances, output times, ensemble size, random number generator, seed, stream assignment and software version. For exact replay, also record how increments are assigned to channels and subdivided when a step is retried. A common seed alone does not guarantee identical paths across tools.

## Editorial changes and conformance tests

### 12. Publish complete, validated versions of both examples

Find [Example: Kinetic Law Extension](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.ce7ex7fx76ie). Correct the species declaration, equations and XML in this example. In [Example: RateRule](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.mzj4pa925gvj), correct the target, equations and XML through the final closing tag before [Integral types](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.u0ak74s2z4ab).

In both drift terms, remove the stray closing divide tag after the denominator. The divide operator is empty and its enclosing apply must contain exactly two operands. Close the rateRule example with `</rateRule>`, add variable="p1" and use p1 consistently in its equations and MathML. Use y1 consistently in the reaction example and spell hasOnlySubstanceUnits in full. Replace placeholder KiSAO identifiers with the agreed integral vocabulary. Include namespace declarations, units and initial values, then check XML, MathML, Core and package rules separately. Pair the valid examples with failing cases for unknown channels, incompatible units and mixed conventions.

### 13. Test the probability law as well as individual paths

Find [Examples](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.pu0soc61ul7z). Append conformance cases after the XML block in [Example: RateRule](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.mzj4pa925gvj) and before [Integral types](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.u0ak74s2z4ab).

Include a zero-noise ODE, an additive process with known mean and variance, and a multiplicative process that distinguishes Itô and Stratonovich. Check A + B after every step of a closed transfer. Compare two rate rules with amplitudes +1 and −1 over interval h. Their increment covariance is −h with one shared process and zero with independent processes. Reorder declarations and verify the same law. Require path equality only when supplying the same increments by process identity. State ensemble sizes, statistical tolerances and step-refinement criteria.

## Optional guidance and future scope

### 14. Explain when a chemical Langevin approximation is appropriate

Find [Introduction](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.cmbggwrk72x7). Add an explanatory paragraph after the definitions beneath the displayed equation and before [Proposal](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.t7acf2sutu02).

For molecular counts, a reaction with nonnegative propensity a in events per time and count change ν contributes drift νa and amplitude ν√a. For independent forward and reverse channels, the net drift uses their difference while the variance rate uses their sum for unit count changes. At equilibrium the drift can vanish while fluctuations persist. A signed net flux alone cannot determine noise. Specify how counts convert to amounts and concentrations, including volume and Avogadro’s constant when using moles.

### 15. Define spatial scope before extending channel sharing to meshes

Find [Open Questions](https://docs.google.com/document/d/1g_lVAZGEW4VQg_h1yOOHJvMR_Hphp77Ss3_O7HaomF8/edit?tab=t.0#heading=h.25ez8xnkzqb0). Append a separate question about spatial drivers after the last sub-bullet on the choice between KineticLaw and Reaction.

A spatial extension should distinguish local processes per voxel, a driver shared across voxels and explicitly correlated drivers. For increment covariance Qh, require a symmetric positive semidefinite Q and use GQGᵀ for the state covariance rate. Specify whether process identity is local or global and how voxel volume enters each coefficient. For density-dependent reactions with propensity V a(C), count fluctuations scale with √V and concentration fluctuations with 1/√V. Environmental noise need not follow this scaling. Repartitioning voxels should preserve the declared correlations.
