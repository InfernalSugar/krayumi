// Pictures imported as files: the bundler gives their URL.
declare module '*.svg' {
	const src: string;
	export default src;
}
