//! Build the Maladeta peak catalogue and the heightmap quadtree.
//!
//! ```text
//! pyren3d-dem peaks --overpass data/sources/overpass-natural-peak-2026-12-01.json --output data/peaks.geojson
//! pyren3d-dem quad --input data/terrain/dem.pyr --output data/terrain/quad --tile 64
//! pyren3d-dem quad --input Copernicus_DSM_COG_10_N42_00_E000_00_DEM.tif --bbox 0.50,42.57,0.73,42.71 --output data/terrain
//! ```
//!
//! The GeoTIFF path crops GLO-30 to `dem.pyr` and writes the quadtree next to it.
//! A `.pyr` input is the local extract (north-up f32 posts) and only rebuilds the tree.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use pyren3d_dem::{crop_geotiff, peaks_from_overpass, peaks_to_geojson, HeightGrid};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let cmd = args.next().unwrap_or_else(|| "help".into());
    let rest: Vec<String> = args.collect();
    let result = match cmd.as_str() {
        "peaks" => cmd_peaks(&rest),
        "quad" => cmd_quad(&rest),
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown command {other}\n\n{}", help_text())),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("pyren3d-dem: {err}");
            ExitCode::from(1)
        }
    }
}

fn cmd_peaks(args: &[String]) -> Result<(), String> {
    let overpass = flag(args, "--overpass").ok_or("--overpass is required")?;
    let output = flag(args, "--output").ok_or("--output is required")?;
    let text = fs::read_to_string(&overpass).map_err(|e| format!("{overpass}: {e}"))?;
    let peaks = peaks_from_overpass(&text)?;
    if let Some(parent) = PathBuf::from(&output).parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&output, peaks_to_geojson(&peaks)).map_err(|e| format!("{output}: {e}"))?;
    let catalog = peaks.iter().filter(|p| p.catalog).count();
    println!(
        "wrote {} peaks ({} catalogue) to {output}",
        peaks.len(),
        catalog
    );
    Ok(())
}

fn cmd_quad(args: &[String]) -> Result<(), String> {
    let input = flag(args, "--input").ok_or("--input is required")?;
    let output = flag(args, "--output").ok_or("--output is required")?;
    let tile: u32 = flag(args, "--tile")
        .unwrap_or_else(|| "64".into())
        .parse()
        .map_err(|_| "--tile must be an integer")?;
    let out = PathBuf::from(&output);
    let grid = if input.ends_with(".tif") || input.ends_with(".tiff") {
        let bbox = flag(args, "--bbox").unwrap_or_else(|| "0.50,42.57,0.73,42.71".into());
        let (min_lon, min_lat, max_lon, max_lat) = parse_bbox(&bbox)?;
        let bytes = fs::read(&input).map_err(|e| format!("{input}: {e}"))?;
        let grid = crop_geotiff(&bytes, min_lon, min_lat, max_lon, max_lat)?;
        fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        grid.write_pyr(&out.join("dem.pyr"))?;
        println!(
            "cropped {input} to {}×{} posts ({:.0}–{:.0} m)",
            grid.width,
            grid.height,
            grid_min(&grid),
            grid.max_sample()
        );
        grid
    } else {
        HeightGrid::read_pyr_path(PathBuf::from(&input).as_path())?
    };
    let tree = grid.quadtree(tile);
    let quad_dir = if input.ends_with(".tif") || input.ends_with(".tiff") {
        out.join("quad")
    } else {
        out
    };
    tree.write_dir(&quad_dir)?;
    println!(
        "wrote {} quadtree levels to {}",
        tree.levels.len(),
        quad_dir.display()
    );
    Ok(())
}

fn grid_min(grid: &HeightGrid) -> f32 {
    // max_sample walks the vec; the minimum is only for the log line.
    let mut min = f32::MAX;
    for row in 0..grid.height as i32 {
        for col in 0..grid.width as i32 {
            min = min.min(grid.at(row, col));
        }
    }
    min
}

fn parse_bbox(s: &str) -> Result<(f64, f64, f64, f64), String> {
    let parts: Vec<f64> = s
        .split(',')
        .map(|p| p.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("bbox must be minLon,minLat,maxLon,maxLat, got {s}"))?;
    if parts.len() != 4 {
        return Err(format!("bbox must be minLon,minLat,maxLon,maxLat, got {s}"));
    }
    Ok((parts[0], parts[1], parts[2], parts[3]))
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn print_help() {
    print!("{}", help_text());
}

fn help_text() -> &'static str {
    "\
pyren3d-dem peaks --overpass <overpass.json> --output <peaks.geojson>
pyren3d-dem quad --input <dem.pyr|dem.tif> --output <dir> [--tile 64] [--bbox 0.50,42.57,0.73,42.71]

peaks   reads an Overpass `natural=peak` snapshot and writes the catalogue.
        UIAA 1995 altitudes replace OSM `ele` for the 15 Maladeta summits.
quad    builds a heightmap quadtree. A GeoTIFF is cropped to the bbox and
        stored as dem.pyr; a .pyr file is already that extract.
"
}
