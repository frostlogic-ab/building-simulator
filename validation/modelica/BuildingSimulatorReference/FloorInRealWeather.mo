within BuildingSimulatorReference;
model FloorInRealWeather "The same floor in the weather of buildings/two-rooms, with sun"
  extends FloorWithRadiators(isRealWeather = true);
end FloorInRealWeather;
