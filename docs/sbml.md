# Experimental SBML SDE reader

## Download an example

Each link opens a complete SBML file. Save it under `examples/` and load
the file contents in [Python](python.md), [JavaScript](javascript.md) or
[Rust](rust.md).

| Model | SBML file | Method | What to check |
| --- | --- | --- | --- |
| Ornstein-Uhlenbeck | [ou.xml](../examples/ou.xml) | `euler_maruyama` | Mean reversion toward 1 |
| Conserved transfer | [transfer.xml](../examples/transfer.xml) | `euler_maruyama` | Constant sum of the two states |
| Geometric Brownian motion | [geometric_brownian.xml](../examples/geometric_brownian.xml) | `euler_maruyama` | Noise grows with the state |
| Stratonovich noise | [stratonovich.xml](../examples/stratonovich.xml) | `euler_heun` | Correct stochastic interpretation |
| Stiff mean reversion | [stiff_ou.xml](../examples/stiff_ou.xml) | `drift_implicit_euler_maruyama` | Damping at large steps |
| Spatial lattice | [spatial_lattice.xml](../examples/spatial_lattice.xml) | `euler_maruyama` | Coupling between adjacent sites |

The reader accepts a
subset of SBML Level 3 Core versions 1 and 2. The private XML namespace
`urn:sbmlsim:sde:0` is experimental. Use a separate SBML validator to
check full Core conformance and units.

## Defining a stochastic term

Put one `sde:stochastic` inside the Core `annotation` of a `kineticLaw`
or `rateRule`. The two expressions give the coefficients of dt and dW.
For example, this fragment defines additive noise with coefficient 0.6
and zero drift.

```xml
<annotation>
  <sde:stochastic xmlns:sde="urn:sbmlsim:sde:0" integral="ito">
    <sde:diffusionTerm>
      <math xmlns="http://www.w3.org/1998/Math/MathML"><cn>0.6</cn></math>
    </sde:diffusionTerm>
  </sde:stochastic>
</annotation>
```

- Supply `driftTerm`, `diffusionTerm`, or both. Each takes one MathML
  expression. Missing terms evaluate to zero. An annotated owner completely
  replaces its Core math in SDE simulations. The reader still checks any
  fallback math for supported syntax and identifiers. Unannotated owners
  use their Core math as drift.
- An experimental direct notation also works. Declare `xmlns:sde` in scope,
  set `sde:integral` on the owner and place the terms directly on that owner.
  Use only one notation per owner.
- Choose `ito` with `euler_maruyama` or `stratonovich` with `euler_heun`.
  All annotations in a model must agree.
- Each explicit diffusion term allocates one independent channel, even for
  an expression equal to zero. Drift-only annotations do not allocate a
  channel. With no channels the solver takes deterministic Euler steps with
  no random draws. For a model without annotations use `euler_maruyama`.
  Reaction channels precede rule channels, each group in document order.
  Identical expressions on separate owners receive independent increments.

## State and units

State order follows the species list, then nonconstant parameters in rate
rule order. Give every species an initial amount or concentration. The state
stores amounts, including for boundary species. A concentration is multiplied
by compartment volume on input. In expressions, a species identifier means
amount when `hasOnlySubstanceUnits="true"` and concentration otherwise.
The reader converts both drift and diffusion of a concentration rate rule
to amount coefficients by multiplying by the fixed volume.

Reactions use signed stoichiometry to apply the same drift and Wiener
increment to all participating non-boundary species. Specify a kinetic law,
explicit constant nonnegative stoichiometries and the required Core boolean
attributes. Constant species participating as reactants or products must be
boundary species. A rate-rule target may participate as a reactant or
product only if it is a boundary species.

Use fixed compartments of positive size and three spatial dimensions.
Parameters and kinetic-law local parameters need explicit finite values.
Local parameters shadow global names within their kinetic law. A nonconstant
global parameter requires exactly one rate rule. Unit declarations are
metadata. Use consistent units throughout the model.

## Formula support and limits

The MathML subset accepts finite plain real and integer numbers, identifiers,
the SBML time `csymbol`, `pi`, `exponentiale` and the following operators.

| Operation | MathML | Arguments |
| --- | --- | --- |
| Addition and multiplication | `plus`, `times` | One or more |
| Negation and subtraction | `minus` | One or two |
| Division and power | `divide`, `power` | Two |
| Square root and unary functions | `root`, `exp`, `ln`, `abs`, `sin`, `cos` | One |

The reader rejects unsupported model constructs, including assignment and
algebraic rules, events, initial assignments, conversion factors, variable
stoichiometry, changing volumes, delays, `rateOf`, distributions and unknown
required packages. Foreign metadata can appear in notes and annotations.

Input is limited to 1 MiB, 512 states, 512 channels, and 2,048 reactions
and rate rules combined. Each expression has a depth limit of 64 and
a budget of 8,192 expression nodes. The solver also limits trajectory
storage and total coefficient evaluations.
