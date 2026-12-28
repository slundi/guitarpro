mod command_convert;
mod command_duplicates;
mod command_export;
mod command_extract;
mod command_fingering;
mod command_form;
mod command_info;
mod command_lilypond;
mod command_midi;
mod command_mscz;
mod command_render;
mod command_repeats;
mod command_timeline;
mod drawing;
mod loader;

use bpaf::{Parser, construct};

#[derive(Debug)]
enum Commands {
    Info(command_info::InfoArgs),
    Convert(command_convert::ConvertArgs),
    Extract(command_extract::ExtractArgs),
    Duplicates(command_duplicates::DuplicatesArgs),
    Repeats(command_repeats::RepeatsArgs),
    Form(command_form::FormArgs),
    Fingering(command_fingering::FingeringArgs),
    Mscz(command_mscz::MsczArgs),
    ExportMidi(command_midi::ExportMidiArgs),
    RenderSvg(command_render::RenderSvgArgs),
    ExportPdf(command_export::ExportPdfArgs),
    ExportTypst(command_export::ExportTypstArgs),
    ExportLatex(command_export::ExportLatexArgs),
    ExportLilypond(command_lilypond::ExportLilypondArgs),
    Timeline(command_timeline::TimelineArgs),
}

fn parse_command() -> Commands {
    let info = command_info::info_args().map(Commands::Info);
    let convert = command_convert::convert_args().map(Commands::Convert);
    let extract = command_extract::extract_args().map(Commands::Extract);
    let duplicates = command_duplicates::duplicates_args().map(Commands::Duplicates);
    let repeats = command_repeats::repeats_args().map(Commands::Repeats);
    let form = command_form::form_args().map(Commands::Form);
    let fingering = command_fingering::fingering_args().map(Commands::Fingering);
    let mscz = command_mscz::mscz_args().map(Commands::Mscz);
    let export_midi = command_midi::export_midi_args().map(Commands::ExportMidi);
    let render_svg = command_render::render_svg_args().map(Commands::RenderSvg);
    let export_pdf = command_export::export_pdf_args().map(Commands::ExportPdf);
    let export_typst = command_export::export_typst_args().map(Commands::ExportTypst);
    let export_latex = command_export::export_latex_args().map(Commands::ExportLatex);
    let export_lilypond = command_lilypond::export_lilypond_args().map(Commands::ExportLilypond);
    let timeline = command_timeline::timeline_args().map(Commands::Timeline);

    construct!([
        info,
        convert,
        extract,
        duplicates,
        repeats,
        form,
        fingering,
        mscz,
        export_midi,
        render_svg,
        export_pdf,
        export_typst,
        export_latex,
        export_lilypond,
        timeline
    ])
    .to_options()
    .descr("Inspect and process Guitar Pro score files")
    .version(env!("CARGO_PKG_VERSION"))
    .run()
}

fn main() {
    let result = match parse_command() {
        Commands::Info(args) => command_info::run(&args),
        Commands::Convert(args) => command_convert::run(&args),
        Commands::Extract(args) => command_extract::run(&args),
        Commands::Duplicates(args) => command_duplicates::run(&args),
        Commands::Repeats(args) => command_repeats::run(&args),
        Commands::Form(args) => command_form::run(&args),
        Commands::Fingering(args) => command_fingering::run(&args),
        Commands::Mscz(args) => command_mscz::run(&args),
        Commands::ExportMidi(args) => command_midi::run(&args),
        Commands::RenderSvg(args) => command_render::run(&args),
        Commands::ExportPdf(args) => command_export::run_pdf(&args),
        Commands::ExportTypst(args) => command_export::run_typst(&args),
        Commands::ExportLatex(args) => command_export::run_latex(&args),
        Commands::ExportLilypond(args) => command_lilypond::run(&args),
        Commands::Timeline(args) => command_timeline::run(&args),
    };
    if let Err(e) = result {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
