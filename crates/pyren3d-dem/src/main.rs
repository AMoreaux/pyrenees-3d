//! `pyren3d-dem tile` downloads (or reads) one Copernicus GLO-30 COG, crops it
//! to a WGS 84 box, and writes a static heightmap quadtree. `detail` then adds
//! the MDT05 levels 5 and 6 beside it, and `wcs-plan` lists the requests that
//! fetch MDT05.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use pyren3d_dem::{
    add_detail, mosaic, plan_strips, read_dem, write_tileset, DetailOptions, GLO30_TILE_NAME,
    GLO30_URL, MDT05_PIXEL_DEG, STRIP_OVERLAP_DEG, WCS_MAX_PX,
};
use pyren3d_terrain::{peaks_from_overpass, peaks_to_geojson, Wgs84Bounds};

#[derive(Parser, Debug)]
#[command(
    name = "pyren3d-dem",
    version,
    about = "Tile a Copernicus GLO-30 DEM into a heightmap quadtree for Pyrénées 3D"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Crop a GLO-30 tile and write a static heightmap quadtree.
    Tile(TileArgs),
    /// Turn an Overpass `natural=peak` snapshot into the catalogue GeoJSON.
    Peaks(PeaksArgs),
    /// Add the fine levels (MDT05, US-15) to an existing tileset, keeping levels 0 to 4.
    Detail(DetailArgs),
    /// Print the WCS requests (`name<TAB>url`) that fetch MDT05 for a box, in strips.
    WcsPlan(WcsPlanArgs),
}

#[derive(Args, Debug)]
struct DetailArgs {
    /// MDT05 GeoTIFF (integer or float, geographic). Repeat for the WCS strips: they are joined.
    #[arg(long = "mdt05", required = true)]
    mdt05: Vec<PathBuf>,
    /// Tileset written by `tile`. Its `index.json` is updated.
    #[arg(long, default_value = "data/tiles/maladeta")]
    tiles: PathBuf,
    /// Fine levels to add after the base (levels 5 and 6 on the Maladeta tileset).
    #[arg(long, default_value_t = 2)]
    levels: u32,
    /// Width, inside the raster edge, over which MDT05 is blended toward GLO-30.
    #[arg(long, default_value_t = pyren3d_terrain::DEFAULT_FEATHER_M)]
    feather_m: f64,
}

#[derive(Args, Debug)]
struct WcsPlanArgs {
    #[arg(long, default_value_t = 0.50)]
    west: f64,
    #[arg(long, default_value_t = 42.57)]
    south: f64,
    #[arg(long, default_value_t = 0.73)]
    east: f64,
    #[arg(long, default_value_t = 42.71)]
    north: f64,
}

#[derive(Args, Debug)]
struct TileArgs {
    /// Western bound, degrees east of Greenwich.
    #[arg(long, default_value_t = 0.50)]
    west: f64,
    /// Southern bound, degrees north.
    #[arg(long, default_value_t = 42.57)]
    south: f64,
    /// Eastern bound, degrees east of Greenwich.
    #[arg(long, default_value_t = 0.73)]
    east: f64,
    /// Northern bound, degrees north.
    #[arg(long, default_value_t = 42.71)]
    north: f64,
    /// Existing GeoTIFF. When omitted, the N42 E000 GLO-30 COG is downloaded into `--cache`.
    #[arg(long)]
    input: Option<PathBuf>,
    /// Output directory (`index.json` and `{level}/{x}/{y}.u16`). Gitignored by default.
    #[arg(long, default_value = "data/tiles/maladeta")]
    output: PathBuf,
    /// Download cache for the source COG.
    #[arg(long, default_value = "data/cache")]
    cache: PathBuf,
    /// Quadtree depth. Default picks a leaf spacing near 30 m.
    #[arg(long)]
    max_level: Option<u32>,
    /// Intervals along one tile edge. Files store this plus one shared sample.
    #[arg(long, default_value_t = 64)]
    segments: u32,
    /// Leaf sample spacing used when `--max-level` is omitted.
    #[arg(long, default_value_t = 30.0)]
    target_spacing_m: f64,
    /// Dataset name stored in `index.json`.
    #[arg(long, default_value = "maladeta")]
    name: String,
}

#[derive(Args, Debug)]
struct PeaksArgs {
    /// Overpass JSON (`node[natural=peak]` inside the Maladeta box).
    #[arg(long)]
    overpass: PathBuf,
    /// Catalogue written for the viewer. Compiled in from `data/peaks.geojson`.
    #[arg(long, default_value = "data/peaks.geojson")]
    output: PathBuf,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Tile(args) => tile(args),
        Command::Peaks(args) => peaks(args),
        Command::Detail(args) => detail(args),
        Command::WcsPlan(args) => wcs_plan(&args),
    }
}

fn wcs_plan(args: &WcsPlanArgs) -> Result<()> {
    let bounds = Wgs84Bounds {
        west: args.west,
        south: args.south,
        east: args.east,
        north: args.north,
    };
    let strips = plan_strips(bounds, MDT05_PIXEL_DEG, WCS_MAX_PX, STRIP_OVERLAP_DEG)?;
    for strip in strips {
        println!("{}\t{}", strip.file_name(), strip.url());
    }
    Ok(())
}

fn detail(args: DetailArgs) -> Result<()> {
    let mut strips = Vec::new();
    for path in &args.mdt05 {
        eprintln!("reading {}", path.display());
        let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
        strips.push(read_dem(file).with_context(|| path.display().to_string())?);
    }
    let (dem, report) = mosaic(&strips)?;
    drop(strips);
    if args.mdt05.len() > 1 {
        eprintln!(
            "joined {} strips: {}×{} px, {} overlapping samples, largest difference {:.2} m",
            args.mdt05.len(),
            dem.width,
            dem.height,
            report.overlap_samples,
            report.max_abs_diff_m
        );
    }
    eprintln!(
        "MDT05 {}×{} px, origin {:.6}°E {:.6}°N, pixel {:.8}°",
        dem.width, dem.height, dem.origin_lon, dem.origin_lat, dem.pixel_size_lon
    );
    add_detail(
        &dem,
        &args.tiles,
        &DetailOptions {
            levels: args.levels,
            feather_m: args.feather_m,
        },
    )?;
    eprintln!("{}", pyren3d_terrain::ATTRIBUTION_MDT05);
    Ok(())
}

fn peaks(args: PeaksArgs) -> Result<()> {
    let text = fs::read_to_string(&args.overpass)
        .with_context(|| format!("read {}", args.overpass.display()))?;
    let peaks = peaks_from_overpass(&text).map_err(|err| anyhow::anyhow!(err))?;
    if let Some(parent) = args.output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
        }
    }
    let json = peaks_to_geojson(&peaks);
    fs::write(&args.output, json).with_context(|| format!("write {}", args.output.display()))?;
    let catalog = peaks.iter().filter(|peak| peak.catalog).count();
    eprintln!(
        "{} peaks ({} in the catalogue) -> {}",
        peaks.len(),
        catalog,
        args.output.display()
    );
    Ok(())
}

fn tile(args: TileArgs) -> Result<()> {
    if args.segments == 0 {
        bail!("--segments must be at least 1");
    }
    if !args.west.is_finite()
        || !args.south.is_finite()
        || !args.east.is_finite()
        || !args.north.is_finite()
    {
        bail!("bounds must be finite");
    }
    if args.west >= args.east || args.south >= args.north {
        bail!("bounds are empty: west < east and south < north are required");
    }
    let bounds = Wgs84Bounds {
        west: args.west,
        south: args.south,
        east: args.east,
        north: args.north,
    };
    let input = ensure_source(&args.cache, args.input)?;
    eprintln!("reading {}", input.display());
    let dem = read_dem(File::open(&input).with_context(|| format!("open {}", input.display()))?)?;
    eprintln!(
        "DEM {}×{} px, origin {:.6}°E {:.6}°N, pixel {:.8}° × {:.8}°",
        dem.width,
        dem.height,
        dem.origin_lon,
        dem.origin_lat,
        dem.pixel_size_lon,
        dem.pixel_size_lat
    );
    if let Some(aneto) = dem.sample_bilinear(0.65665, 42.63115) {
        eprintln!(
            "check near Pico Aneto: {aneto:.1} m on the 30 m grid (summit 3404 m is sharper than one posting)"
        );
    }
    let index = write_tileset(
        &dem,
        bounds,
        &args.name,
        args.segments,
        args.max_level,
        args.target_spacing_m,
        &args.output,
    )?;
    eprintln!("{}", index.attribution);
    eprintln!("source {} ({})", index.source.tile, GLO30_TILE_NAME);
    Ok(())
}

fn ensure_source(cache: &PathBuf, input: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(path) = input {
        if !path.is_file() {
            bail!("input GeoTIFF not found: {}", path.display());
        }
        return Ok(path);
    }
    fs::create_dir_all(cache).with_context(|| format!("create {}", cache.display()))?;
    let dest = cache.join(format!("{GLO30_TILE_NAME}.tif"));
    if dest.is_file() && fs::metadata(&dest)?.len() > 1_000_000 {
        eprintln!("using cached {}", dest.display());
        return Ok(dest);
    }
    eprintln!("downloading {GLO30_URL}");
    let client = reqwest::blocking::Client::builder()
        .user_agent("pyren3d-dem/0.1 (terrain tiling; Copernicus DEM GLO-30)")
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .context("HTTP client")?;
    let mut response = client
        .get(GLO30_URL)
        .send()
        .context("download GLO-30 tile")?;
    if !response.status().is_success() {
        bail!("download failed: HTTP {}", response.status());
    }
    let partial = dest.with_extension("tif.part");
    let mut file =
        File::create(&partial).with_context(|| format!("create {}", partial.display()))?;
    io::copy(&mut response, &mut file).context("write GLO-30 tile")?;
    file.flush()?;
    fs::rename(&partial, &dest)?;
    Ok(dest)
}
