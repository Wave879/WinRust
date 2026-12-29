//! DriveFS 135 stores a protobuf in properties.driveway_account. This is a private format:
//! check both the shape and the byte totals, and fall back to Windows on unrecognized data.
use super::Space;

fn number(input: &mut &[u8]) -> Option<u64> {
    let mut result = 0;
    for shift in (0..64).step_by(7) {
        let byte = *input.split_off_first()?;
        if shift == 63 && byte > 1 { return None; }
        result |= u64::from(byte & 127) << shift;
        if byte < 128 { return Some(result); }
    }
    None
}

enum Value<'a> { Int(u64), Data(&'a [u8]), Fixed }

fn field(mut data: &[u8], id: u64) -> Option<Value<'_>> {
    let mut found = None;
    while !data.is_empty() {
        let key = number(&mut data)?;
        if key >> 3 == 0 { return None; }
        let value = match key & 7 {
            0 => Value::Int(number(&mut data)?),
            2 => {
                let len = usize::try_from(number(&mut data)?).ok()?;
                Value::Data(data.split_off(..len)?)
            }
            wire @ (1 | 5) => { data.split_off(..if wire == 1 { 8 } else { 4 })?; Value::Fixed }
            _ => return None,
        };
        if key >> 3 == id && found.replace(value).is_some() { return None; }
    }
    found
}

pub(super) fn parse(mut data: &[u8]) -> Option<Space> {
    for id in [2, 3, 1] {
        let Value::Data(child) = field(data, id)? else { return None; };
        data = child;
    }
    let int = |id| match field(data, id)? { Value::Int(v) => Some(v), _ => None };
    let (limit, free, used) = (int(7)?, int(8)?, int(10)?);
    if limit == 0 || limit > i64::MAX as u64 || limit != int(1)? || free.checked_add(used)? != limit { return None; }
    Some((free, limit))
}

#[cfg(test)]
mod tests {
    use super::parse;

    fn record(bytes: &[u8]) -> Vec<u8> {
        let n = bytes.len() as u8;
        [vec![18, n + 4, 26, n + 2, 10, n], bytes.to_vec()].concat()
    }

    #[test]
    fn reads_free_and_total_bytes_not_cache_sizes() {
        let b = record(&[8, 128, 1, 56, 128, 1, 64, 98, 80, 30, 98, 0]);
        assert_eq!(parse(&b), Some((98, 128)));
        for n in 0..b.len() { assert_eq!(parse(&b[..n]), None); }
        assert_eq!(parse(&record(&[8, 20, 56, 20, 64, 0, 80, 20])), Some((0, 20)));
    }

    #[test]
    fn rejects_ambiguous_invalid_or_unrecognized_data() {
        for b in [
            record(&[8, 20, 56, 20, 64, 9, 80, 10]), record(&[8, 20, 56, 21, 64, 11, 80, 10]),
            record(&[8, 20, 56, 20, 64, 10, 80, 10, 64, 10]), record(&[8, 0, 56, 0, 64, 0, 80, 0]),
            record(&[8, 20, 56, 20, 64, 10]), record(&[8, 20, 56, 20, 64, 10, 80, 10, 22]),
            vec![0xff; 12], vec![18, 0xff, 1, 1],
        ] { assert_eq!(parse(&b), None); }
    }
}
