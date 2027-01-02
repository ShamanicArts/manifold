        if let Ok(study) = std::env::var("PAIR") {
            let (control, mode) = match study.as_str() {
                "Filament" => ("stack", Pattern::Held),
                "Belfry" => ("point", Pattern::Held),
                "Ternion" => ("tuning", Pattern::Held),
                "Parallax" => ("link", Pattern::Parallax),
                "Kiln" => ("mix", Pattern::KilnDrive),
                "Lilt" => ("wet", Pattern::LiltDrive),
                _ => panic!("unknown pair"),
            };
            let param = x.params.iter().find(|p| p.title == control).unwrap().id;
            assert_eq!(rate, 48000);
            for (side, target) in [("A", 0.), ("B", 1.)] {
                let staged = create(None);
                staged.render(mode, false, rate, Some((param,target)));
                let state = host::state(&staged.c);
                drop(staged);
                let len = 5 * rate;
                let render = |fixed| {
                    let ready = create(Some(&state));
                    for p in &x.params {
                        let v = ready.params.iter().find(|t| t.id == p.id).unwrap().value;
                        let wanted = if p.id == param { target } else { p.value };
                        assert!((v-wanted).abs() < 0.00001, "{} {} != {}",p.title,v,wanted);
                    }
                    ready.render(mode, fixed, len, None)
                };
                let samples = render(false);
                assert!(rms(&samples)>1e-6 && peak(&samples)<1.0);
                let repeat = render(false);
                assert_eq!(delta(&samples,&repeat),0.);
                let fixed = render(true);
                let file: Vec<_> = fixed.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
                std::fs::write(format!("{study}-{side}.fixed"), file).unwrap();
                println!("{study} {control} {side} {} {} {}",peak(&samples),rms(&samples),delta(&samples,&fixed));
                let file: Vec<_> = samples.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
                std::fs::write(format!("{study}-{side}.raw"), file).unwrap();
            }
            continue;
        }
