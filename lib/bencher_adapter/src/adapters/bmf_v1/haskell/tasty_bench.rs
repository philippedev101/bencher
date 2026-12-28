use bencher_json::{
    BenchmarkName, ParameterSet,
    project::{
        measure::built_in::{
            BuiltInMeasure as _, default::Latency, dotnet::Allocated, haskell::GcCopied,
        },
        report::Adapter,
    },
};
use rust_decimal::{Decimal, prelude::ToPrimitive as _};

use crate::{
    Adaptable, Settings,
    adapters::bmf_v1::{csv, leaf::LeafResults},
    results::adapter_results::AdapterResults,
};

/// tasty-bench's `--csv` report. Only the name can be quoted or span lines.
/// The header is the same for CPU time (the default) and wall time.
pub struct AdapterHaskellTastyBench;

impl Adaptable for AdapterHaskellTastyBench {
    fn parse(input: &str, _settings: Settings) -> Option<AdapterResults> {
        let (mut rest, rts) = Self::split_header(input)?;
        let mut results = LeafResults::default();
        while !rest.is_empty() {
            let (name, after) = csv::field(rest)?;
            let after = after.strip_prefix(',')?;
            let (row, next) = after.split_once('\n').unwrap_or((after, ""));
            rest = next;
            let mut cells = row.strip_suffix('\r').unwrap_or(row).split(',');
            let mean = word(cells.next()?)?;
            let twice_std_dev = word(cells.next()?)?;
            // csvEstimate prints twice the integer standard deviation in picoseconds.
            if !twice_std_dev.is_multiple_of(2) {
                return None;
            }
            let bytes = if rts {
                let allocated = word(cells.next()?)?;
                let copied = word(cells.next()?)?;
                // measureUntil scales only the first two counts per iteration. The peak
                // covers the process since startup, including earlier benchmarks.
                let _peak = word(cells.next()?)?;
                Some((allocated, copied))
            } else {
                None
            };
            if cells.next().is_some() {
                return None;
            }

            let Ok(name) = BenchmarkName::try_from(name.into_owned()) else {
                results.skip_benchmark();
                continue;
            };
            let Some(mut variant) = results.new_variant(name, ParameterSet::default()) else {
                continue;
            };
            variant.insert(Latency::name_id(), "mean", nanos(mean)?);
            variant.insert(Latency::name_id(), "std_dev", nanos(twice_std_dev)? / 2.0);
            if let Some((allocated, copied)) = bytes {
                variant.insert(Allocated::name_id(), "mean", allocated.to_f64()?);
                variant.insert(GcCopied::name_id(), "mean", copied.to_f64()?);
            }
        }
        results.finish_with_skips(Adapter::HaskellTastyBench)
    }
}

impl AdapterHaskellTastyBench {
    /// The rows and whether they include RTS statistics, only for the two exact headers.
    pub(crate) fn split_header(input: &str) -> Option<(&str, bool)> {
        let (suffix, rows) = input
            .strip_prefix("Name,Mean (ps),2*Stdev (ps)")?
            .split_once('\n')?;
        match suffix.strip_suffix('\r').unwrap_or(suffix) {
            "" => Some((rows, false)),
            ",Allocated,Copied,Peak Memory" => Some((rows, true)),
            _ => None,
        }
    }
}

/// Each numeric field is a Haskell `Word64` printed by `show`.
fn word(cell: &str) -> Option<u64> {
    if cell.starts_with('+') || (cell.len() > 1 && cell.starts_with('0')) {
        return None;
    }
    cell.parse().ok()
}

fn nanos(picoseconds: u64) -> Option<f64> {
    Decimal::from_i128_with_scale(i128::from(picoseconds), 3).to_f64()
}

#[cfg(test)]
mod test_haskell_tasty_bench {
    use bencher_json::{BmfVersion, project::report::Adapter};
    use pretty_assertions::assert_eq;

    use crate::{
        Adaptable as _, Settings,
        adapters::bmf_v1::test_util::{assert_ignores_average, assert_variant, convert_v1},
        results::adapter_results::Skipped,
    };

    const ADAPTER: Adapter = Adapter::HaskellTastyBench;
    const HEADER: &str = "Name,Mean (ps),2*Stdev (ps)";
    const RTS: &str = "Name,Mean (ps),2*Stdev (ps),Allocated,Copied,Peak Memory";

    // Captured with tasty-bench 0.5.1 and GHC 9.12.4, with and without +RTS -T.
    #[test]
    fn tasty_bench_names_and_nanoseconds() {
        for adapter in [ADAPTER, Adapter::Magic] {
            let results = convert_v1(adapter, "haskell/tasty_bench/basic.csv");
            assert_eq!(results.resolved_adapter, Some(ADAPTER));
            assert_eq!(results.skipped, Skipped::default());
            assert_eq!(results.inner.len(), 4);
            for (name, mean, std_dev) in [
                ("All.reverse", 2421.029, 418.805),
                ("All.lists.map.one, two", 177.647, 46.477),
                ("All.lists.map.say \"λ\"", 527.476, 125.884),
                ("All.two\nlines", 39.44, 10.615),
            ] {
                assert_variant(
                    &results,
                    name,
                    "{}",
                    &[("latency", vec![("mean", mean), ("std_dev", std_dev)])],
                );
            }
        }
    }

    #[test]
    fn tasty_bench_per_iteration_bytes_only() {
        let results = convert_v1(ADAPTER, "haskell/tasty_bench/rts.csv");
        assert_variant(
            &results,
            "All.reverse",
            "{}",
            &[
                ("latency", vec![("mean", 2389.718), ("std_dev", 486.848)]),
                ("allocated", vec![("mean", 24001.0)]),
                ("gc-copied", vec![("mean", 68.0)]),
            ],
        );
        assert_variant(
            &results,
            "All.lists.map.one, two",
            "{}",
            &[
                ("latency", vec![("mean", 191.287), ("std_dev", 32.391)]),
                ("allocated", vec![("mean", 2080.0)]),
                ("gc-copied", vec![("mean", 0.0)]),
            ],
        );
        assert_eq!(results.skipped, Skipped::default());
    }

    // --time-mode wall --stdev Infinity runs once and writes zero for the spread.
    #[test]
    fn tasty_bench_single_run() {
        let results = convert_v1(ADAPTER, "haskell/tasty_bench/wall.csv");
        assert_variant(
            &results,
            "All.reverse",
            "{}",
            &[("latency", vec![("mean", 39926.272), ("std_dev", 0.0)])],
        );
        assert_ignores_average(ADAPTER, "haskell/tasty_bench/basic.csv");
    }

    #[test]
    fn tasty_bench_skips_invalid_and_repeated_names() {
        let input = format!("{HEADER}\r\n,1,2\r\nfoo,1,2\r\nfoo,2,4");
        let results = ADAPTER
            .convert(&input, Settings::new(None, BmfVersion::V1))
            .unwrap();
        assert_variant(
            &results,
            "foo",
            "{}",
            &[("latency", vec![("mean", 0.001), ("std_dev", 0.001)])],
        );
        assert_eq!(results.skipped.benchmarks, 1);
        assert_eq!(results.skipped.variants, 1);
    }

    #[test]
    fn tasty_bench_magic_reserves_only_the_exact_headers() {
        let settings = Settings::new(None, BmfVersion::V1);
        for (header, bytes) in [(HEADER, ""), (RTS, ",10,20,30")] {
            let input = format!("{header}\r\n\"All.timeout: 5s\nretry\",1000,200{bytes}\r\n");
            let results = ADAPTER.convert(&input, settings).unwrap();
            assert_eq!(Adapter::Magic.convert(&input, settings), Some(results));
        }
        let timer = format!("{HEADER}: 5s\n");
        let results = Adapter::Magic.convert(&timer, settings).unwrap();
        assert_eq!(results.resolved_adapter, Some(Adapter::JsTime));
    }

    #[test]
    fn tasty_bench_refuses_other_headers_and_broken_reports() {
        for input in [
            format!("{HEADER}\n"),
            format!("log\n{HEADER}\nfoo,1,2"),
            format!("{HEADER},Other\nfoo,1,2,3"),
            "Name,Mean,Stddev\nfoo,1,2".to_owned(),
            "Name,Mean (ns),2*Stdev (ns)\nfoo,1,2".to_owned(),
            format!("{HEADER}\nfoo,1,2\n{HEADER}\nbar,3,4"),
            format!("{RTS}\nfoo,1,2"),
            format!("{RTS}\nfoo,1,2,3,,5"),
            format!("{RTS}\nfoo,1,2,3,4,NaN"),
        ]
        .into_iter()
        .chain(
            [
                "bar,1",
                "bar,1,2,3",
                "bar,,2",
                "bar,1,",
                "bar,NaN,2",
                "bar,1,inf",
                "bar,-1,2",
                "bar,+1,2",
                "bar,01,2",
                "bar,1.0,2",
                "bar,1,3",
                "bar,18446744073709551616,0",
                "\"broken,1,2",
                "bad\"quote,1,2",
                "\"bar\"x,1,2",
                "\"All.timeout: 5s\nretry\",1000,",
                "trailing log",
            ]
            .map(|row| format!("{HEADER}\nfoo,1,2\n{row}")),
        ) {
            for adapter in [ADAPTER, Adapter::Magic] {
                assert_eq!(
                    adapter.convert(&input, Settings::new(None, BmfVersion::V1)),
                    None,
                    "{adapter}: {input}"
                );
            }
        }
    }
}
