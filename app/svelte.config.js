// Deprecated since Svelte 5.62 and still working. Moving off them is a change of its own; until then these three do not
// fail the build. Every other warning does.
const LATER = ['action_deprecated', 'class_directive_deprecated', 'const_tag_deprecated'];

export default { compilerOptions: { warningFilter: (warning) => !LATER.includes(warning.code) } };
