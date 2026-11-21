import { geoGraticule10, geoOrthographic, geoPath } from "d3-geo";
import { feature } from "topojson-client";
import type { Topology, GeometryCollection } from "topojson-specification";
import atlas from "world-atlas/land-110m.json";

const topology = atlas as unknown as Topology<{ land: GeometryCollection }>;
const land = feature(topology, topology.objects.land);
const grid = geoGraticule10();

export function WeatherGlobe({ city, lat, lon }: { city: string; lat: number; lon: number }) {
  const projection = geoOrthographic().rotate([-lon, -lat]).translate([150, 115]).scale(108);
  const path = geoPath(projection);
  return <figure className="weather-globe">
    <svg viewBox="0 0 300 230" role="img" aria-label={`Globus mit dem Wetterstandort ${city}`}>
      <circle cx="150" cy="115" r="108" fill="#101f34" />
      <path d={path(land) ?? ""} fill="#437373" />
      <path d={path(grid) ?? ""} stroke="#86a8bd" opacity=".38" fill="none" strokeWidth=".6" />
      <circle cx="150" cy="115" r="7" fill="none" stroke="#fff" />
      <circle cx="150" cy="115" r="3" fill="#ffc484" />
    </svg>
    <figcaption>{city} · {Math.abs(lat).toFixed(2)}° {lat < 0 ? "S" : "N"} · {Math.abs(lon).toFixed(2)}° {lon < 0 ? "W" : "O"}</figcaption>
  </figure>;
}
